#!/usr/bin/env python3
"""
Clean-Room Lore-Accurate 3951 BBY Telos IV Architectural, Signage & Terrain 4x Texture Overhaul.

Generates 82 high-resolution (1024x1024; 512x512 for 128px single plaques) clean-room procedural
PNG overrides into `pack/textures/overrides/tel_*.png`, covering all three Telos IV biomes
(strictly excluding R4 `211tel` Swoop Track, animated flipbooks, skyboxes, and crash decals):
  - Citadel Station (`201tel`-`209tel`, `220tel`-`222tel`): brushed anodized Republic alloy &
    weathered burnt-ochre bulkheads, structural beams, metallic grates, deck tiles, doors,
    control monitors, and razor-sharp upright canon Aurebesh station signage/billboards.
  - Restoration Zone & Military Base (`231tel`-`233tel`): seamless coastal basalt rock, grassy
    cliff transitions, layered highland grass, rugged tree bark, moss-weathered Republic bunker
    steel, and heavy military trim trusses.
  - Polar Plateau & Secret Jedi Academy (`261tel`-`262tel`): windswept crystalline glacial snow,
    glaciated mountain crags, honed ancient Jedi frost-marble, carved relief dado walls, arched
    sanctuary alcoves, fluted silver moldings, and dark ashlar slate decks.

100% clean-room procedural synthesis (NumPy + Pillow + canon Aurebesh SDF glyphs).
All PNGs are authored upright top-down (`texture_upgrade.rs::decode_override_png` automatically
flips scanlines to KOTOR II TPC bottom-up order via `PR_OVR_PNG_V2_VFLIP`).
"""
from __future__ import annotations

import argparse
import math
import sys
import time
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path
from typing import Callable

import numpy as np
from PIL import Image, ImageDraw, ImageFilter

_TOOLS_DIR = Path(__file__).resolve().parent
if str(_TOOLS_DIR) not in sys.path:
    sys.path.insert(0, str(_TOOLS_DIR))
from build_nar_shaddaa_assets import render_aurebesh_text  # noqa: E402

REPO_ROOT = _TOOLS_DIR.parent.parent
OUT_DIR = REPO_ROOT / "pack" / "textures" / "overrides"


# ============================================================================
# 1. Shared Seamless Procedural Material & Heightfield PBR-Baking Engine
# ============================================================================

def periodic_noise(size: int, seed: int, min_freq: float = 2.0, max_freq: float = 64.0, beta: float = 1.65) -> np.ndarray:
    """100% seamlessly tileable 2D spectral fBm noise in [0, 1] via 2D FFT."""
    rng = np.random.default_rng(seed)
    fy = np.fft.fftfreq(size)[:, None] * size
    fx = np.fft.rfftfreq(size)[None, :] * size
    freq = np.sqrt(fx * fx + fy * fy)
    # Smooth band-limited power-law spectrum
    amp = np.where((freq >= min_freq) & (freq <= max_freq), 1.0 / np.maximum(freq, 1.0) ** beta, 0.0)
    # Soft roll-off near max_freq to prevent ringing
    amp *= np.exp(-0.5 * (np.maximum(0.0, freq - max_freq * 0.72) / max(1.0, max_freq * 0.28)) ** 2)
    phase = rng.uniform(0.0, 2.0 * math.pi, size=amp.shape)
    spec = amp * (np.cos(phase) + 1j * np.sin(phase))
    spec[0, 0] = 0.0
    field = np.fft.irfft2(spec, s=(size, size)).astype(np.float32)
    mn, mx = float(field.min()), float(field.max())
    if mx - mn < 1e-6:
        return np.full((size, size), 0.5, dtype=np.float32)
    return (field - mn) / (mx - mn)


def periodic_anisotropic_noise(
    size: int,
    seed: int,
    fx_scale: float = 1.0,
    fy_scale: float = 12.0,
    beta: float = 1.35,
    max_freq: float = 180.0,
) -> np.ndarray:
    """100% seamlessly tileable anisotropic directional grain (brushed metal, wood bark, strata)."""
    rng = np.random.default_rng(seed)
    fy = np.fft.fftfreq(size)[:, None] * size * fy_scale
    fx = np.fft.rfftfreq(size)[None, :] * size * fx_scale
    freq = np.sqrt(fx * fx + fy * fy)
    amp = np.where((freq >= 1.5) & (freq <= max_freq), 1.0 / np.maximum(freq, 1.0) ** beta, 0.0)
    phase = rng.uniform(0.0, 2.0 * math.pi, size=amp.shape)
    spec = amp * (np.cos(phase) + 1j * np.sin(phase))
    spec[0, 0] = 0.0
    field = np.fft.irfft2(spec, s=(size, size)).astype(np.float32)
    std = float(field.std())
    if std < 1e-6:
        return np.zeros((size, size), dtype=np.float32)
    return np.clip(field / (std * 3.0), -1.0, 1.0)


def box_blur_periodic(arr: np.ndarray, radius: int) -> np.ndarray:
    """Fast 2-pass periodic box blur using np.roll cumulative sums."""
    if radius <= 0:
        return arr.copy()
    k = 2 * radius + 1
    # Horizontal
    p = np.pad(arr, ((0, 0), (radius, radius)), mode="wrap")
    cs = np.cumsum(np.pad(p, ((0, 0), (1, 0))), axis=1, dtype=np.float64)
    h = ((cs[:, k:] - cs[:, :-k]) / k).astype(np.float32)
    # Vertical
    p2 = np.pad(h, ((radius, radius), (0, 0)), mode="wrap")
    cs2 = np.cumsum(np.pad(p2, ((1, 0), (0, 0))), axis=0, dtype=np.float64)
    return ((cs2[k:, :] - cs2[:-k, :]) / k).astype(np.float32)


def height_shade(
    base_rgb: np.ndarray,
    height: np.ndarray,
    bump_strength: float = 18.0,
    ao_strength: float = 0.48,
    edge_wear: float = 0.18,
    spec_strength: float = 0.16,
    light_dir: tuple[float, float, float] = (-0.28, -0.48, 0.83),
    max_rgb: float = 216.0,
    grime_drips: float = 0.0,
    drip_seed: int = 77,
) -> tuple[np.ndarray, np.ndarray, np.ndarray]:
    """
    Shades a float32 RGB canvas `(H, W, 3)` (0..255) using a seamless float32 heightfield (0..1).
    Features deep 3D machined bevel contrast, multi-radius seam/baseboard AO, metallic edge-wear,
    and optional gravity-driven vertical oil/rust seam drips matching 3951 BBY Republic wear.
    Returns `(shaded_rgb_f32, ao_mask_01, convex_edge_01)` for further wear/envmap alpha passes.
    """
    gx = (np.roll(height, -1, axis=1) - np.roll(height, 1, axis=1)) * 0.5 * bump_strength
    gy = (np.roll(height, -1, axis=0) - np.roll(height, 1, axis=0)) * 0.5 * bump_strength
    inv_len = 1.0 / np.sqrt(gx * gx + gy * gy + 1.0)
    nx = -gx * inv_len
    ny = -gy * inv_len
    nz = inv_len

    lx, ly, lz = light_dir
    ln = math.sqrt(lx * lx + ly * ly + lz * lz)
    lx, ly, lz = lx / ln, ly / ln, lz / ln
    ndl = np.clip(nx * lx + ny * ly + nz * lz, 0.0, 1.0)
    # Half-vector with viewer along +Z
    hx, hy, hz = lx, ly, lz + 1.0
    hn = math.sqrt(hx * hx + hy * hy + hz * hz)
    spec = np.power(np.clip((nx * hx + ny * hy + nz * hz) / hn, 0.0, 1.0), 16.0)

    # Multi-scale curvature AO (tight groove + medium bevel + soft 18px seam/baseboard halo)
    blur_s = box_blur_periodic(height, 3)
    blur_m = box_blur_periodic(height, 10)
    blur_l = box_blur_periodic(height, 20)
    concavity = np.clip(
        (blur_s - height) * 4.6 + (blur_m - height) * 2.6 + (blur_l - height) * 1.4,
        0.0,
        1.0,
    )
    convex = np.clip((height - blur_s) * 5.8, 0.0, 1.0)
    ao = np.clip(1.0 - concavity * ao_strength, 0.22, 1.0)

    out = base_rgb.copy()
    # Optional gravity-driven vertical grime/rust streaking below horizontal seams, vents & bolts
    if grime_drips > 0.0:
        seam_src = np.clip((0.40 - height) * 3.8, 0.0, 1.0)
        drip = seam_src.copy()
        for step in range(1, 20):
            drip = np.maximum(drip, np.roll(seam_src, step * 2, axis=0) * (0.89 ** step))
        s = height.shape[0]
        drip_n = periodic_noise(s, drip_seed, 4.0, 52.0, 1.35)
        drip_m = np.clip(
            drip * np.clip((drip_n - 0.34) * 2.4, 0.0, 1.0) * grime_drips
            + concavity * (0.35 + 0.65 * drip_n) * grime_drips * 0.85,
            0.0,
            0.62,
        )
        grime_col = np.array([34.0, 28.0, 22.0], dtype=np.float32)
        out = out * (1.0 - drip_m[:, :, None]) + grime_col[None, None, :] * drip_m[:, :, None]

    # Deep 3D directional lighting centered around ~1.01 on flat surfaces (preserves authentic luminance while popping bevels!)
    shade = (0.58 + 0.52 * ndl) * ao
    out = out * shade[:, :, None]
    out += (convex[:, :, None] * edge_wear + spec[:, :, None] * spec_strength) * (base_rgb * 0.48 + 78.0)
    return np.clip(out, 0.0, max_rgb), ao, convex


def periodic_worley(size: int, seed: int, cells_x: int = 16, cells_y: int = 16) -> tuple[np.ndarray, np.ndarray]:
    """Fast 100% seamlessly tileable 2D Worley/Voronoi cellular rock/bark distance fields (f1, f2-f1)."""
    rng = np.random.default_rng(seed)
    # Generate 1 jittered feature point per grid cell (vectorized over 3x3 neighbor offsets!)
    px = rng.uniform(0.08, 0.92, size=(cells_y, cells_x)).astype(np.float32)
    py = rng.uniform(0.08, 0.92, size=(cells_y, cells_x)).astype(np.float32)
    yy, xx = np.mgrid[0:size, 0:size].astype(np.float32)
    gx = (xx / size) * cells_x
    gy = (yy / size) * cells_y
    ix = np.floor(gx).astype(np.int32)
    iy = np.floor(gy).astype(np.int32)
    fx = gx - ix
    fy = gy - iy

    f1 = np.full((size, size), 1e6, dtype=np.float32)
    f2 = np.full((size, size), 1e6, dtype=np.float32)
    for dy in (-1, 0, 1):
        ny = (iy + dy) % cells_y
        for dx in (-1, 0, 1):
            nx = (ix + dx) % cells_x
            ddx = (dx + px[ny, nx]) - fx
            ddy = (dy + py[ny, nx]) - fy
            d = np.sqrt(ddx * ddx + ddy * ddy)
            mask1 = d < f1
            f2 = np.where(mask1, f1, np.minimum(f2, d))
            f1 = np.where(mask1, d, f1)
    return np.clip(f1, 0.0, 1.4), np.clip(f2 - f1, 0.0, 1.4)


def make_metal_canvas(
    size: int,
    base_col: tuple[float, float, float],
    seed: int,
    vertical_brush: bool = True,
    grain_amp: float = 13.5,
    mottle_amp: float = 18.0,
    warm_grime: float = 0.12,
    scratches: int = 210,
) -> tuple[np.ndarray, np.ndarray]:
    """Builds a rich tactile brushed/cast-duracrete 3951 BBY Republic alloy canvas `(H,W,3)` + micro-height `(H,W)`."""
    # Enforce rich tactile floor so architectural panels NEVER read flat/plastic at mid-range
    g_amp = max(grain_amp, 11.5)
    m_amp = max(mottle_amp, 16.0)
    if vertical_brush:
        brush = periodic_anisotropic_noise(size, seed + 1, fx_scale=0.58, fy_scale=11.0, beta=1.18, max_freq=240.0)
        fine = periodic_anisotropic_noise(size, seed + 2, fx_scale=0.28, fy_scale=7.0, beta=0.92, max_freq=360.0)
    else:
        brush = periodic_anisotropic_noise(size, seed + 1, fx_scale=11.0, fy_scale=0.58, beta=1.18, max_freq=240.0)
        fine = periodic_anisotropic_noise(size, seed + 2, fx_scale=7.0, fy_scale=0.28, beta=0.92, max_freq=360.0)
    mottle = periodic_noise(size, seed + 3, 2.0, 28.0, 1.50) - 0.5
    mid_grit = periodic_noise(size, seed + 4, 20.0, 130.0, 1.10) - 0.5
    micro_pit = periodic_noise(size, seed + 6, 76.0, 360.0, 0.88) - 0.5
    fleck_hi = periodic_noise(size, seed + 7, 56.0, 340.0, 0.90)
    # Crisp cast-duracrete / rolled-alloy micro-pits & bright mineral/metal flecks
    pits = np.clip((0.23 - (micro_pit + 0.5)) * 4.6, 0.0, 1.0)
    flecks = np.clip((fleck_hi - 0.77) * 4.2, 0.0, 1.0)

    # Crisp oriented micro-scratches & industrial wear scuffs (matching Ebon Hawk "used universe" metal!)
    sc_mask = np.zeros((size, size), dtype=np.float32)
    if scratches > 0:
        rng = np.random.default_rng(seed + 409)
        sc_img = Image.new("L", (size, size), 0)
        dr = ImageDraw.Draw(sc_img)
        for _ in range(scratches):
            x0 = int(rng.integers(0, size))
            y0 = int(rng.integers(0, size))
            length = float(rng.uniform(12.0, size * 0.075))
            ang = float(rng.normal(math.pi * 0.5 if vertical_brush else 0.0, 0.45))
            x1 = int(x0 + math.cos(ang) * length)
            y1 = int(y0 + math.sin(ang) * length)
            val = int(rng.integers(75, 225))
            dr.line([(x0, y0), (x1, y1)], fill=val, width=1)
        sc_mask = np.asarray(sc_img, dtype=np.float32) / 255.0

    rgb = np.empty((size, size, 3), dtype=np.float32)
    rgb[:, :, 0] = base_col[0]
    rgb[:, :, 1] = base_col[1]
    rgb[:, :, 2] = base_col[2]
    delta = (
        brush * (g_amp * 0.88)
        + fine * (g_amp * 0.55)
        + mottle * (m_amp * 1.48)
        + mid_grit * (g_amp * 1.08)
        + micro_pit * (g_amp * 0.72)
        - pits * 22.0
        + flecks * 14.0
        + sc_mask * 18.0
    )
    rgb += delta[:, :, None]
    # Subtle warm/cool rolled oxidation mottling (Star Wars lived-in station steel & duracrete!)
    g_eff = max(warm_grime, 0.14)
    ox_field = periodic_noise(size, seed + 5, 3.0, 40.0, 1.38)
    gmask = np.clip((ox_field - 0.42) * 2.5, 0.0, 1.0) * g_eff
    rgb[:, :, 0] = rgb[:, :, 0] * (1.0 - gmask * 0.46) + 74.0 * (gmask * 0.46)
    rgb[:, :, 1] = rgb[:, :, 1] * (1.0 - gmask * 0.54) + 54.0 * (gmask * 0.54)
    rgb[:, :, 2] = rgb[:, :, 2] * (1.0 - gmask * 0.64) + 34.0 * (gmask * 0.64)
    h_micro = (
        0.5
        + brush * 0.042
        + fine * 0.028
        + mottle * 0.056
        + mid_grit * 0.044
        + micro_pit * 0.030
        - pits * 0.052
        + flecks * 0.020
        + sc_mask * 0.022
    )
    return np.clip(rgb, 0.0, 226.0), h_micro.astype(np.float32)


def envmap_alpha(
    ao: np.ndarray,
    height: np.ndarray,
    base_alpha: float = 228.0,
    matte_mask: np.ndarray | None = None,
    gloss_mask: np.ndarray | None = None,
    seed: int = 0,
) -> np.ndarray:
    """
    Generates physically plausible KOTOR II `CM_baremetal` alpha map:
    higher alpha (250..255) = matte (grooves, seams, grime, painted stripes),
    lower alpha (160..235) = clean brushed metallic reflection.
    """
    s = height.shape[0]
    n = (periodic_noise(s, seed + 911, 4.0, 48.0, 1.4) - 0.5) * 14.0
    # Crevices & deep seams become matte (255)
    seam_matte = np.clip((1.0 - ao) * 2.6 + np.clip(0.45 - height, 0.0, 0.45) * 2.4, 0.0, 1.0)
    a = base_alpha + n + seam_matte * (255.0 - base_alpha)
    if matte_mask is not None:
        a = a * (1.0 - matte_mask) + 253.0 * matte_mask
    if gloss_mask is not None:
        a = a * (1.0 - gloss_mask) + np.maximum(128.0, base_alpha - 44.0) * gloss_mask
    return np.clip(a, 110.0, 255.0).astype(np.uint8)


def save_tex(name: str, rgb: np.ndarray, alpha: np.ndarray | None = None, max_rgb: float = 218.0) -> Path:
    OUT_DIR.mkdir(parents=True, exist_ok=True)
    out_path = OUT_DIR / f"{name}.png"
    rgb_u8 = np.clip(rgb, 0.0, max_rgb).astype(np.uint8)
    if alpha is not None:
        rgba = np.dstack([rgb_u8, alpha.astype(np.uint8)])
        Image.fromarray(rgba, mode="RGBA").save(out_path, optimize=False, compress_level=6)
    else:
        Image.fromarray(rgb_u8, mode="RGB").save(out_path, optimize=False, compress_level=6)
    return out_path


# ---------------------------------------------------------------------------
# Heightfield Drawing Primitives (Clean Anti-Aliased Bevels, Grooves, Bolts)
# ---------------------------------------------------------------------------

def carve_hline(h: np.ndarray, y_frac: float, width_px: int = 5, depth: float = 0.20, x0_f: float = 0.0, x1_f: float = 1.0) -> None:
    """Deep 3D machined horizontal bevel channel with dark recessed core, chamfer slope & crisp catch-light lip."""
    s = h.shape[0]
    y = int(round(y_frac * s)) % s
    x0 = max(0, int(round(x0_f * s)))
    x1 = min(s, int(round(x1_f * s)))
    half = max(2, width_px // 2 + 1)
    d_eff = depth * 1.24
    for dy in range(-half - 4, half + 5):
        yy = (y + dy) % s
        d = abs(dy)
        if d <= half - 1:
            h[yy, x0:x1] -= d_eff
        elif d == half:
            h[yy, x0:x1] -= d_eff * 0.78
        elif d == half + 1:
            h[yy, x0:x1] -= d_eff * 0.36
        elif d == half + 2:
            h[yy, x0:x1] += d_eff * 0.16  # crisp chamfer catch-light lip
        elif d == half + 3:
            h[yy, x0:x1] += d_eff * 0.08


def carve_vline(h: np.ndarray, x_frac: float, width_px: int = 5, depth: float = 0.20, y0_f: float = 0.0, y1_f: float = 1.0) -> None:
    """Deep 3D machined vertical bevel channel with dark recessed core, chamfer slope & crisp catch-light lip."""
    s = h.shape[0]
    x = int(round(x_frac * s)) % s
    y0 = max(0, int(round(y0_f * s)))
    y1 = min(s, int(round(y1_f * s)))
    half = max(2, width_px // 2 + 1)
    d_eff = depth * 1.24
    for dx in range(-half - 4, half + 5):
        xx = (x + dx) % s
        d = abs(dx)
        if d <= half - 1:
            h[y0:y1, xx] -= d_eff
        elif d == half:
            h[y0:y1, xx] -= d_eff * 0.78
        elif d == half + 1:
            h[y0:y1, xx] -= d_eff * 0.36
        elif d == half + 2:
            h[y0:y1, xx] += d_eff * 0.16
        elif d == half + 3:
            h[y0:y1, xx] += d_eff * 0.08


def carve_rect_bevel(
    h: np.ndarray,
    x0_f: float,
    y0_f: float,
    x1_f: float,
    y1_f: float,
    delta: float = -0.14,
    bevel_px: int = 6,
) -> np.ndarray:
    """Adds a smoothly beveled rectangular recess (delta < 0) or boss (delta > 0); returns interior mask."""
    s = h.shape[0]
    x0, y0 = int(round(x0_f * s)), int(round(y0_f * s))
    x1, y1 = int(round(x1_f * s)), int(round(y1_f * s))
    x0c, y0c = max(0, x0), max(0, y0)
    x1c, y1c = min(s, x1), min(s, y1)
    if x1c <= x0c or y1c <= y0c:
        return np.zeros((s, s), dtype=np.float32)
    yy, xx = np.mgrid[y0c:y1c, x0c:x1c]
    dist = np.minimum(np.minimum(xx - x0, x1 - 1 - xx), np.minimum(yy - y0, y1 - 1 - yy)).astype(np.float32)
    t = np.clip((dist + 0.5) / max(1.0, float(bevel_px)), 0.0, 1.0)
    smooth = t * t * (3.0 - 2.0 * t)
    h[y0c:y1c, x0c:x1c] += delta * smooth
    mask = np.zeros((s, s), dtype=np.float32)
    mask[y0c:y1c, x0c:x1c] = smooth
    return mask


def carve_pill(
    h: np.ndarray,
    x0_f: float,
    y0_f: float,
    x1_f: float,
    y1_f: float,
    delta: float = -0.18,
    bevel_px: int = 7,
) -> np.ndarray:
    """Beveled rounded pill slot (vertical or horizontal) for Citadel & bunker recesses."""
    s = h.shape[0]
    x0, y0 = x0_f * s, y0_f * s
    x1, y1 = x1_f * s, y1_f * s
    cx, cy = 0.5 * (x0 + x1), 0.5 * (y0 + y1)
    hw, hh = max(1.0, 0.5 * (x1 - x0)), max(1.0, 0.5 * (y1 - y0))
    r = min(hw, hh)
    pad = bevel_px + 4
    ix0, iy0 = max(0, int(x0) - pad), max(0, int(y0) - pad)
    ix1, iy1 = min(s, int(x1) + pad), min(s, int(y1) + pad)
    yy, xx = np.mgrid[iy0:iy1, ix0:ix1].astype(np.float32)
    qx = np.maximum(np.abs(xx - cx) - (hw - r), 0.0)
    qy = np.maximum(np.abs(yy - cy) - (hh - r), 0.0)
    sdf = np.sqrt(qx * qx + qy * qy) - r  # negative inside
    t = np.clip(-sdf / max(1.0, float(bevel_px)), 0.0, 1.0)
    smooth = t * t * (3.0 - 2.0 * t)
    h[iy0:iy1, ix0:ix1] += delta * smooth
    mask = np.zeros((s, s), dtype=np.float32)
    mask[iy0:iy1, ix0:ix1] = smooth
    return mask


def carve_bolt(h: np.ndarray, rgb: np.ndarray, cx_f: float, cy_f: float, r_px: float = 7.0, recessed: bool = True) -> None:
    """Carves a precision recessed tie-bolt pocket or raised hex bolt."""
    s = h.shape[0]
    cx, cy = cx_f * s, cy_f * s
    pad = int(r_px * 2.2) + 4
    ix0, iy0 = max(0, int(cx) - pad), max(0, int(cy) - pad)
    ix1, iy1 = min(s, int(cx) + pad), min(s, int(cy) + pad)
    yy, xx = np.mgrid[iy0:iy1, ix0:ix1].astype(np.float32)
    d = np.sqrt((xx - cx) ** 2 + (yy - cy) ** 2)
    if recessed:
        # Chamfered outer ring + deep circular pocket + inner bolt head
        ring = np.clip((r_px * 1.25 - d) / (r_px * 0.4), 0.0, 1.0)
        hole = np.clip((r_px * 0.85 - d) / (r_px * 0.25), 0.0, 1.0)
        head = np.clip((r_px * 0.45 - d) / (r_px * 0.15), 0.0, 1.0)
        h[iy0:iy1, ix0:ix1] -= ring * 0.14 + hole * 0.18 - head * 0.11
        rgb[iy0:iy1, ix0:ix1] *= (1.0 - hole * 0.42 + head * 0.18)[:, :, None]
    else:
        head = np.clip((r_px - d) / max(1.5, r_px * 0.3), 0.0, 1.0)
        h[iy0:iy1, ix0:ix1] += head * 0.10


def draw_poly_height(size: int, pts_norm: list[tuple[float, float]], fill: float = 1.0, blur_r: float = 2.0) -> np.ndarray:
    im = Image.new("L", (size, size), 0)
    dr = ImageDraw.Draw(im)
    pts = [(int(round(x * size)), int(round(y * size))) for x, y in pts_norm]
    dr.polygon(pts, fill=255)
    if blur_r > 0:
        im = im.filter(ImageFilter.GaussianBlur(radius=blur_r))
    return (np.asarray(im, dtype=np.float32) / 255.0) * fill


def stamp_aurebesh(
    rgb: np.ndarray,
    text: str,
    box: tuple[int, int, int, int],
    color: tuple[int, int, int],
    glow: float = 0.28,
    stroke: float = 0.088,
    vertical: bool = False,
) -> None:
    """Stamps crisp upright canon Aurebesh (horizontal or vertical column) onto RGB float32 canvas."""
    x0, y0, x1, y1 = box
    bw, bh = max(8, x1 - x0), max(8, y1 - y0)
    if vertical:
        # Stack individual characters top-to-bottom cleanly
        chars = [c for c in text if not c.isspace()]
        if not chars:
            return
        step = bh / len(chars)
        for i, ch in enumerate(chars):
            cy0 = int(round(y0 + i * step))
            cy1 = int(round(y0 + (i + 1) * step))
            ch_h = max(8, cy1 - cy0 - 2)
            mask = render_aurebesh_text(ch_h, bw, ch, 0.08, 0.92, 0.06, 0.94, stroke_frac=stroke)
            if glow > 0.0:
                m_im = Image.fromarray(np.clip(mask * 255.0, 0, 255).astype(np.uint8), mode="L")
                g = np.asarray(m_im.filter(ImageFilter.GaussianBlur(radius=1.6)), dtype=np.float32) / 255.0
                a = np.clip(mask + g * glow, 0.0, 1.0)
            else:
                a = mask
            col = np.array(color, dtype=np.float32)[None, None, :]
            sub = rgb[cy0 : cy0 + ch_h, x0:x1]
            rgb[cy0 : cy0 + ch_h, x0:x1] = np.clip(sub * (1.0 - a[:, :, None] * 0.72) + col * a[:, :, None], 0.0, 222.0)
        return
    mask = render_aurebesh_text(bh, bw, text, 0.02, 0.98, 0.08, 0.92, stroke_frac=stroke)
    if glow > 0.0:
        m_im = Image.fromarray(np.clip(mask * 255.0, 0, 255).astype(np.uint8), mode="L")
        g = np.asarray(m_im.filter(ImageFilter.GaussianBlur(radius=1.8)), dtype=np.float32) / 255.0
        a = np.clip(mask + g * glow, 0.0, 1.0)
    else:
        a = mask
    col = np.array(color, dtype=np.float32)[None, None, :]
    sub = rgb[y0:y1, x0:x1]
    rgb[y0:y1, x0:x1] = np.clip(sub * (1.0 - a[:, :, None] * 0.75) + col * a[:, :, None], 0.0, 222.0)


# ============================================================================
# 2. CITADEL STATION WALLS & BULKHEADS (16 Textures — 1024x1024)
# ============================================================================

def build_tel_wl06() -> None:
    """Cast Republic architectural duracrete/alloy wall slab w/ rich mineral aggregate, 4 tie-bolt pockets & edge rails."""
    s = 1024
    rgb, h = make_metal_canvas(s, (124, 121, 117), seed=101, vertical_brush=True, grain_amp=13.0, mottle_amp=22.0, warm_grime=0.20)
    # Rich speckled cast-duracrete aggregate grain & pitted mineral pores (matches vanilla tactile depth!)
    agg_dark = periodic_noise(s, 102, 36.0, 320.0, 0.90)
    agg_light = periodic_noise(s, 108, 44.0, 340.0, 0.88)
    pit_mask = np.clip((0.24 - agg_dark) * 4.2, 0.0, 1.0)
    fleck_mask = np.clip((agg_light - 0.75) * 3.8, 0.0, 1.0)
    h = h - pit_mask * 0.055 + fleck_mask * 0.022
    rgb = rgb - pit_mask[:, :, None] * 26.0 + fleck_mask[:, :, None] * 16.0
    # Subtle weathered cast-form horizontal pour strata
    pour = periodic_anisotropic_noise(s, 109, fx_scale=6.0, fy_scale=0.8, beta=1.45)
    rgb += pour[:, :, None] * 7.5
    h += pour * 0.016
    # Subtle horizontal architectural form joints
    for yf in (0.015, 0.50, 0.985):
        carve_hline(h, yf, width_px=2, depth=0.06)
    # Crisp lighter brushed vertical edge rails (0..4.2% & 95.8..100%)
    for (x0, x1) in ((0.0, 0.038), (0.962, 1.0)):
        m = carve_rect_bevel(h, x0, 0.0, x1, 1.0, delta=0.10, bevel_px=6)
        rgb = rgb * (1.0 - m[:, :, None] * 0.32) + np.array([158, 155, 150], dtype=np.float32) * (m[:, :, None] * 0.32)
    carve_vline(h, 0.041, width_px=4, depth=0.16)
    carve_vline(h, 0.959, width_px=4, depth=0.16)
    # 4 recessed structural tie-bolt pockets matching exact vanilla positions
    for bx in (0.255, 0.745):
        for by in (0.255, 0.745):
            carve_bolt(h, rgb, bx, by, r_px=15.0, recessed=True)
    # Subtle oil/rust drip patina below each tie-bolt & top rail
    yy, xx = np.mgrid[0:s, 0:s].astype(np.float32) / s
    for bx in (0.255, 0.745):
        for by in (0.255, 0.745):
            drip = np.exp(-((xx - bx) / 0.020) ** 2) * np.clip((yy - by) / 0.14, 0.0, 1.0) * np.exp(-np.maximum(0.0, yy - by) / 0.15)
            rgb[:, :, 0] -= drip * 18.0
            rgb[:, :, 1] -= drip * 22.0
            rgb[:, :, 2] -= drip * 26.0
    shaded, _, _ = height_shade(rgb, h, bump_strength=24.0, ao_strength=0.56, edge_wear=0.22, spec_strength=0.14, grime_drips=0.34, drip_seed=101)
    save_tex("tel_wl06", shaded)


def build_tel_wl03() -> None:
    """Dark olive-charcoal armored Citadel wall w/ upper triangular chevron fins & 3 tall channels."""
    s = 1024
    rgb, h = make_metal_canvas(s, (54, 59, 52), seed=103, vertical_brush=True, grain_amp=7.5, mottle_amp=12.0, warm_grime=0.18)
    # Horizontal mid-belt seam & lower kick rail
    carve_hline(h, 0.445, width_px=5, depth=0.18)
    carve_hline(h, 0.945, width_px=6, depth=0.18)
    # Vertical bay dividers (3 columns)
    for xf in (0.005, 0.333, 0.667, 0.995):
        carve_vline(h, xf, width_px=5, depth=0.18)
    # Upper triangular/trapezoidal angled chevron fins matching vanilla 1:1
    for cx in (0.167, 0.500, 0.833):
        tri = draw_poly_height(s, [(cx - 0.145, 0.01), (cx - 0.025, 0.38), (cx + 0.025, 0.38), (cx + 0.145, 0.01)], fill=0.11, blur_r=3.0)
        h += tri
        # Crisp diagonal seam outlines along chevron edges
        im_l = Image.new("L", (s, s), 0)
        dr = ImageDraw.Draw(im_l)
        dr.line([(int((cx - 0.15) * s), 0), (int((cx - 0.03) * s), int(0.39 * s))], fill=255, width=6)
        dr.line([(int((cx + 0.15) * s), 0), (int((cx + 0.03) * s), int(0.39 * s))], fill=255, width=6)
        seam = np.asarray(im_l.filter(ImageFilter.GaussianBlur(1.2)), dtype=np.float32) / 255.0
        h -= seam * 0.16
    # 3 tall vertical recessed pill-channels (spanning upper to lower wall)
    for cx in (0.167, 0.500, 0.833):
        m_out = carve_pill(h, cx - 0.050, 0.38, cx + 0.050, 0.93, delta=-0.16, bevel_px=9)
        m_in = carve_pill(h, cx - 0.026, 0.42, cx + 0.026, 0.90, delta=-0.12, bevel_px=6)
        rgb -= (m_out * 10.0 + m_in * 14.0)[:, :, None]
        # Small ribbed crossbars inside channel top & bottom
        for yf in (0.39, 0.41, 0.91):
            carve_rect_bevel(h, cx - 0.038, yf, cx + 0.038, yf + 0.010, delta=0.06, bevel_px=2)
    # 3 upper triangular recess cutouts centered between chevrons
    for cx in (0.0, 0.333, 0.667, 1.0):
        tri_u = draw_poly_height(s, [(cx - 0.09, 0.36), (cx, 0.02), (cx + 0.09, 0.36)], fill=0.08, blur_r=2.5)
        h += tri_u
    shaded, _, _ = height_shade(rgb, h, bump_strength=18.0, ao_strength=0.46, edge_wear=0.16, spec_strength=0.16)
    save_tex("tel_wl03", shaded)


def build_tel_wl07() -> None:
    """Twin warm-putty Republic modular Citadel wall bays w/ 2 tall recessed pill-slots & bottom vents."""
    s = 1024
    rgb, h = make_metal_canvas(s, (130, 128, 118), seed=107, vertical_brush=True, grain_amp=6.5, mottle_amp=9.0, warm_grime=0.10)
    # Center twin-bay split & outer seams
    for xf in (0.004, 0.498, 0.506, 0.996):
        carve_vline(h, xf, width_px=5, depth=0.22)
    # Horizontal panel seams (top header, lower plinth)
    carve_hline(h, 0.018, width_px=4, depth=0.16)
    carve_hline(h, 0.855, width_px=4, depth=0.14)
    carve_hline(h, 0.985, width_px=4, depth=0.16)
    # Each bay (left 0.02..0.48, right 0.52..0.98)
    for bx in (0.0, 0.50):
        # Inner perimeter panel bevel groove
        carve_vline(h, bx + 0.032, width_px=3, depth=0.12, y0_f=0.02, y1_f=0.98)
        carve_vline(h, bx + 0.468, width_px=3, depth=0.12, y0_f=0.02, y1_f=0.98)
        # 2 tall vertical recessed pill channels
        for sx in (bx + 0.145, bx + 0.355):
            m = carve_pill(h, sx - 0.036, 0.095, sx + 0.036, 0.725, delta=-0.16, bevel_px=8)
            rgb -= m[:, :, None] * 14.0
            # Inner vertical highlight rib
            carve_rect_bevel(h, sx - 0.010, 0.12, sx + 0.010, 0.70, delta=0.04, bevel_px=3)
        # Bottom recessed 3-slot access vent grille
        vx0, vx1 = bx + 0.215, bx + 0.285
        carve_rect_bevel(h, vx0 - 0.015, 0.895, vx1 + 0.015, 0.968, delta=-0.06, bevel_px=4)
        for vy in (0.910, 0.930, 0.950):
            m_v = carve_rect_bevel(h, vx0, vy, vx1, vy + 0.011, delta=-0.18, bevel_px=2)
            rgb -= m_v[:, :, None] * 46.0
        # Tiny corner fastener pairs
        for fx in (bx + 0.055, bx + 0.445):
            for fy in (0.048, 0.835):
                carve_bolt(h, rgb, fx, fy, r_px=4.5, recessed=True)
    shaded, _, _ = height_shade(rgb, h, bump_strength=16.0, ao_strength=0.40, edge_wear=0.13, spec_strength=0.12)
    save_tex("tel_wl07", shaded)


def build_tel_wl11() -> None:
    """Horizontal interlocking olive-pewter architectural bulkhead slats (8x over 128px)."""
    s = 1024
    rgb, h = make_metal_canvas(s, (110, 111, 100), seed=111, vertical_brush=False, grain_amp=6.5, mottle_amp=8.0, warm_grime=0.08)
    n_slats = 8
    yy = np.arange(s, dtype=np.float32) / s
    for i in range(n_slats):
        y0 = i / n_slats
        y1 = (i + 1) / n_slats
        # Slight panel-to-panel tonal shift + gentle bevel slope across each plank
        in_slat = (yy >= y0) & (yy < y1)
        t = (yy[in_slat] - y0) / (y1 - y0)
        tone = ((i * 37) % 7 - 3) * 1.8
        rgb[in_slat, :] += tone
        h[in_slat, :] += (0.04 * (1.0 - t))[:, None]
        carve_hline(h, y0, width_px=5, depth=0.17)
        # Subtle recessed horizontal shadow bead right below each seam
        carve_hline(h, y0 + 0.014, width_px=2, depth=0.05)
    shaded, _, _ = height_shade(rgb, h, bump_strength=17.0, ao_strength=0.42, edge_wear=0.12, spec_strength=0.11)
    save_tex("tel_wl11", shaded)


def _build_citadel_hw_family(
    name: str,
    base_col: tuple[float, float, float],
    seed: int,
    with_envmap: bool,
    stripe_band: tuple[float, float] | None = None,
    stripe_col: tuple[float, float, float] = (132, 72, 32),
) -> None:
    """Shared generator for iconic Citadel docking/corridor stepped-seam duracrete-alloy wall (`tel_hw1`, `tel_hw1_na`, `tel_hw8`, `tel_hw10`)."""
    s = 1024
    rgb, h = make_metal_canvas(s, base_col, seed=seed, vertical_brush=True, grain_amp=14.0, mottle_amp=22.0, warm_grime=0.24, scratches=260)
    matte = np.zeros((s, s), dtype=np.float32)
    yy, xx = np.mgrid[0:s, 0:s].astype(np.float32) / s

    # Extra cast-duracrete aggregate & coarse tactile pitting matching vanilla 201tel/202tel surface tooth!
    agg_d = periodic_noise(s, seed + 31, 32.0, 320.0, 0.88)
    agg_l = periodic_noise(s, seed + 32, 40.0, 340.0, 0.88)
    pit_m = np.clip((0.25 - agg_d) * 4.2, 0.0, 1.0)
    fleck_m = np.clip((agg_l - 0.76) * 4.0, 0.0, 1.0)
    h = h - pit_m * 0.052 + fleck_m * 0.022
    rgb = rgb - pit_m[:, :, None] * 24.0 + fleck_m[:, :, None] * 14.0

    # Straight, crisp stenciled Republic burnt-ochre district stripe (`tel_hw8`) w/ fine micro-chipping & scuffs (ZERO wide sine wobble!)
    if stripe_band is not None:
        y0, y1 = stripe_band
        in_stripe = ((yy >= y0) & (yy <= y1)).astype(np.float32)
        # Fine high-frequency paint flaking & scuffs concentrated along the RAZOR-STRAIGHT top/bottom borders!
        dist_edge = np.minimum(np.abs(yy - y0), np.abs(yy - y1))
        near_border = np.clip(1.0 - dist_edge / 0.016, 0.0, 1.0)
        chip_hi = periodic_noise(s, seed + 55, 28.0, 260.0, 0.95)
        chip_mid = periodic_noise(s, seed + 56, 12.0, 88.0, 1.25)
        edge_flake = near_border * np.clip((chip_hi * 0.65 + chip_mid * 0.35 - 0.44) * 3.8, 0.0, 1.0)
        body_scuff = np.clip((chip_hi - 0.80) * 4.5, 0.0, 1.0) * 0.55
        st_mask = np.clip(in_stripe * (1.0 - np.maximum(edge_flake, body_scuff)), 0.0, 1.0)
        # Rich weathered Republic burnt-ochre enamel patina
        sc = np.array(stripe_col, dtype=np.float32)[None, None, :]
        pat_ochre = (periodic_noise(s, seed + 57, 4.0, 48.0, 1.40) - 0.5) * 28.0
        grain_delta = (rgb - np.array(base_col, dtype=np.float32)[None, None, :]) * 0.78
        ochre_surf = sc + grain_delta + pat_ochre[:, :, None]
        rgb = rgb * (1.0 - st_mask[:, :, None]) + ochre_surf * st_mask[:, :, None]
        # Crisp painted-edge relief micro-step
        h += st_mask * 0.016
        matte = np.maximum(matte, st_mask * 0.88)

    # Exact 1:1 deep 3D stepped interlocking Citadel bulkhead seams (2 symmetrical columns)
    for col_x in (0.0, 0.48):
        carve_vline(h, col_x + 0.045, width_px=7, depth=0.25, y0_f=0.0, y1_f=0.40)
        carve_hline(h, 0.40, width_px=7, depth=0.25, x0_f=col_x + 0.045, x1_f=col_x + 0.28)
        carve_vline(h, col_x + 0.28, width_px=7, depth=0.25, y0_f=0.40, y1_f=0.52)
        carve_hline(h, 0.52, width_px=7, depth=0.25, x0_f=col_x + 0.11, x1_f=col_x + 0.28)
        carve_vline(h, col_x + 0.11, width_px=7, depth=0.25, y0_f=0.52, y1_f=1.0)
        # Parallel secondary vertical plate joint
        carve_vline(h, col_x + 0.34, width_px=5, depth=0.18)
        # Vertical bolt-ladder notches along upper-left seam
        for i in range(11):
            ny = 0.03 + i * 0.032
            mn = carve_rect_bevel(h, col_x + 0.052, ny, col_x + 0.075, ny + 0.010, delta=-0.18, bevel_px=2)
            rgb -= mn[:, :, None] * 26.0
        # Recessed tie-bolt clusters flanking the stepped bulkhead joint
        for (bx, by) in ((col_x + 0.024, 0.08), (col_x + 0.024, 0.36), (col_x + 0.305, 0.46), (col_x + 0.088, 0.88)):
            carve_bolt(h, rgb, bx, by, r_px=5.5, recessed=True)
    # 5 dark recessed horizontal louver vents at lower-left (`x=0.10..0.138, y=0.56..0.72`) + rust/soot streak below!
    for i in range(5):
        vy = 0.565 + i * 0.032
        mv = carve_rect_bevel(h, 0.100, vy, 0.138, vy + 0.018, delta=-0.26, bevel_px=3)
        rgb -= mv[:, :, None] * 66.0
        matte = np.maximum(matte, mv)
    vent_drip = np.exp(-((xx - 0.119) / 0.026) ** 2) * np.clip((yy - 0.58) / 0.05, 0.0, 1.0) * np.exp(-np.maximum(0.0, yy - 0.72) / 0.22)
    rgb[:, :, 0] -= vent_drip * 18.0
    rgb[:, :, 1] -= vent_drip * 22.0
    rgb[:, :, 2] -= vent_drip * 26.0
    # Small recessed square service latch bottom-center-right
    ml = carve_rect_bevel(h, 0.545, 0.875, 0.578, 0.908, delta=-0.24, bevel_px=3)
    rgb -= ml[:, :, None] * 52.0
    matte = np.maximum(matte, ml)
    # Weathered metallic edge-chipping along seams on burnt-ochre `tel_hw10` (`202tel` TSF arch & benches!)
    if name == "tel_hw10":
        seam_near = np.clip((0.46 - box_blur_periodic(h, 3)) * 5.0, 0.0, 1.0)
        chip_a = np.clip((periodic_noise(s, seed + 61, 24.0, 220.0, 0.95) - 0.52) * 3.2, 0.0, 1.0)
        bare_m = seam_near * chip_a * 0.65
        rgb = rgb * (1.0 - bare_m[:, :, None]) + np.array([148.0, 146.0, 140.0], dtype=np.float32) * bare_m[:, :, None]
    # Heavy baseboard scuffing & floor-contact AO along bottom & top bulkhead headers
    scuff_bot = np.clip((yy - 0.82) / 0.18, 0.0, 1.0)
    scuff_top = np.clip((0.08 - yy) / 0.08, 0.0, 1.0)
    scuff_n = 0.65 + 0.55 * periodic_noise(s, seed + 63, 4.0, 42.0, 1.40)
    rgb *= (1.0 - scuff_bot * 0.28 * scuff_n - scuff_top * 0.18 * scuff_n)[:, :, None]

    shaded, ao, _ = height_shade(
        rgb, h, bump_strength=24.0, ao_strength=0.58, edge_wear=0.22, spec_strength=0.18, grime_drips=0.42, drip_seed=seed + 71
    )
    if with_envmap:
        a = envmap_alpha(ao, h, base_alpha=240.0, matte_mask=matte, seed=seed)
        save_tex(name, shaded, a)
    else:
        save_tex(name, shaded)


def build_tel_hw1() -> None:
    _build_citadel_hw_family("tel_hw1", (98, 94, 89), seed=121, with_envmap=True)


def build_tel_hw1_na() -> None:
    _build_citadel_hw_family("tel_hw1_na", (98, 94, 89), seed=122, with_envmap=False)


def build_tel_hw8() -> None:
    _build_citadel_hw_family("tel_hw8", (96, 92, 87), seed=128, with_envmap=True, stripe_band=(0.33, 0.52), stripe_col=(136, 74, 34))


def build_tel_hw10() -> None:
    _build_citadel_hw_family("tel_hw10", (120, 70, 35), seed=130, with_envmap=False)


def _build_tel_hw3(name: str, with_envmap: bool) -> None:
    """Citadel ventilated corridor wall: weathered steel upper/lower plates + 4-bay louvered air grille."""
    s = 1024
    rgb, h = make_metal_canvas(s, (94, 93, 91), seed=133, vertical_brush=True, grain_amp=9.0, mottle_amp=14.0, warm_grime=0.32)
    matte = np.zeros((s, s), dtype=np.float32)

    # Upper & lower vertical bulkhead seams (y=0..0.30 and y=0.66..1.0)
    for xf in (0.04, 0.25, 0.50, 0.75, 0.96):
        carve_vline(h, xf, width_px=5, depth=0.16, y0_f=0.0, y1_f=0.295)
        carve_vline(h, xf, width_px=5, depth=0.16, y0_f=0.665, y1_f=1.0)
    for xf in (0.14, 0.37, 0.63, 0.86):
        carve_vline(h, xf, width_px=3, depth=0.10, y0_f=0.0, y1_f=0.295)
        carve_vline(h, xf, width_px=3, depth=0.10, y0_f=0.665, y1_f=1.0)
    # Heavy horizontal frame rails bounding the 4-bay louvered air grille (y=0.29..0.67)
    carve_rect_bevel(h, 0.0, 0.285, 1.0, 0.312, delta=0.10, bevel_px=4)
    carve_rect_bevel(h, 0.0, 0.648, 1.0, 0.675, delta=0.10, bevel_px=4)
    # Deep recessed grille cavity across full width
    cav = carve_rect_bevel(h, 0.0, 0.312, 1.0, 0.648, delta=-0.26, bevel_px=8)
    matte = np.maximum(matte, cav * 0.75)

    # 4 recessed bays with crisp horizontal brushed aluminum louver slats
    yy, xx = np.mgrid[0:s, 0:s].astype(np.float32) / s
    for i in range(4):
        bx0 = 0.018 + i * 0.246
        bx1 = bx0 + 0.224
        in_bay = (xx >= bx0) & (xx <= bx1) & (yy >= 0.316) & (yy <= 0.644)
        # 14 crisp horizontal louver slats per bay
        n_slats = 14
        slat_phase = ((yy - 0.316) / (0.644 - 0.316)) * n_slats
        frac = slat_phase - np.floor(slat_phase)
        # Sawtooth louver profile: bright angled aluminum face + dark shadow gap underneath
        slat_h = np.where(frac < 0.72, 0.09 * (1.0 - frac / 0.72), -0.10)
        slat_luma = np.where(frac < 0.72, 148.0 - 46.0 * (frac / 0.72), 26.0)
        # Soft horizontal shading toward vertical mullions
        bx_rel = np.clip((xx - bx0) / max(1e-4, bx1 - bx0), 0.0, 1.0)
        edge_ao = 0.62 + 0.38 * np.maximum(0.0, np.sin(bx_rel * math.pi)) ** 0.35
        h = np.where(in_bay, h + slat_h, h)
        for c, mul in enumerate((0.97, 0.99, 1.03)):
            rgb[:, :, c] = np.where(in_bay, slat_luma * mul * edge_ao, rgb[:, :, c])
        # Subtle drip rust beneath each vent bay onto lower steel
        drip = np.exp(-((xx - 0.5 * (bx0 + bx1)) / 0.11) ** 2) * np.clip((yy - 0.66) / 0.04, 0.0, 1.0) * np.exp(-np.maximum(0.0, yy - 0.67) / 0.12)
        rgb[:, :, 0] = rgb[:, :, 0] * (1.0 - drip * 0.25) + 88.0 * (drip * 0.25)
        rgb[:, :, 1] = rgb[:, :, 1] * (1.0 - drip * 0.35) + 64.0 * (drip * 0.35)
        rgb[:, :, 2] = rgb[:, :, 2] * (1.0 - drip * 0.45) + 46.0 * (drip * 0.45)
    # 5 vertical steel mullions separating bays
    for mx in (0.0, 0.246, 0.492, 0.738, 0.984):
        carve_rect_bevel(h, mx, 0.305, min(1.0, mx + 0.020), 0.655, delta=0.14, bevel_px=4)

    shaded, ao, _ = height_shade(rgb, h, bump_strength=24.0, ao_strength=0.56, edge_wear=0.22, spec_strength=0.18, grime_drips=0.48, drip_seed=133, max_rgb=205.0)
    if with_envmap:
        a = envmap_alpha(ao, h, base_alpha=242.0, matte_mask=matte, seed=133)
        save_tex(name, shaded, a, max_rgb=205.0)
    else:
        save_tex(name, shaded, max_rgb=205.0)


def build_tel_hw3() -> None:
    _build_tel_hw3("tel_hw3", with_envmap=True)


def build_tel_hw3_na() -> None:
    _build_tel_hw3("tel_hw3_na", with_envmap=False)


def build_tel_hw2() -> None:
    """Heavy corridor wall w/ '56' stencil upper-left & recessed horizontal conduit channel + circular valve."""
    s = 1024
    rgb, h = make_metal_canvas(s, (108, 105, 100), seed=134, vertical_brush=True, grain_amp=7.5, mottle_amp=10.0, warm_grime=0.16)
    matte = np.zeros((s, s), dtype=np.float32)
    # Upper & lower paneled steel plates (y=0..0.35 and y=0.77..1.0)
    for xf in (0.18, 0.56, 0.92):
        carve_vline(h, xf, width_px=5, depth=0.18, y0_f=0.0, y1_f=0.34)
        carve_vline(h, xf, width_px=5, depth=0.18, y0_f=0.78, y1_f=1.0)
    carve_rect_bevel(h, 0.60, 0.05, 0.94, 0.29, delta=0.05, bevel_px=5)
    # Recessed dark horizontal service conduit channel (y=0.34..0.78)
    m_ch = carve_rect_bevel(h, 0.0, 0.34, 1.0, 0.78, delta=-0.28, bevel_px=10)
    rgb = rgb * (1.0 - m_ch[:, :, None] * 0.76) + np.array([22, 21, 22], dtype=np.float32) * (m_ch[:, :, None] * 0.76)
    matte = np.maximum(matte, m_ch * 0.85)
    # Parallel ribbed horizontal pipes inside channel
    yy, xx = np.mgrid[0:s, 0:s].astype(np.float32) / s
    for py, pr in ((0.41, 0.036), (0.52, 0.044), (0.65, 0.048)):
        d = np.abs(yy - py) / pr
        in_p = d < 1.0
        cyl = np.sqrt(np.clip(1.0 - d * d, 0.0, 1.0))
        h = np.where(in_p, h + cyl * 0.18, h)
        rgb = np.where(in_p[:, :, None], np.array([46, 44, 44], dtype=np.float32) * (0.42 + 0.75 * cyl[:, :, None]), rgb)
    # Vertical pipe clamp ribs
    for cx in (0.12, 0.38, 0.62, 0.88):
        carve_rect_bevel(h, cx - 0.018, 0.35, cx + 0.018, 0.77, delta=0.10, bevel_px=4)
    # Iconic circular junction valve cap on lower-right conduit (`cx=0.73, cy=0.61`)
    d_v = np.sqrt((xx - 0.73) ** 2 + (yy - 0.61) ** 2)
    in_v = d_v < 0.088
    dome = np.sqrt(np.clip(1.0 - (d_v / 0.088) ** 2, 0.0, 1.0))
    h = np.where(in_v, 0.54 + dome * 0.22, h)
    rgb = np.where(in_v[:, :, None], np.array([92, 90, 88], dtype=np.float32) * (0.65 + 0.50 * dome[:, :, None]), rgb)
    # Stenciled industrial numeral '56' in upper-left panel (1:1 vanilla position)
    im_s = Image.new("L", (s, s), 0)
    dr = ImageDraw.Draw(im_s)
    # Geometric industrial stencil "5" and "6"
    # "5"
    dr.rectangle([int(0.24 * s), int(0.20 * s), int(0.36 * s), int(0.225 * s)], fill=220)
    dr.rectangle([int(0.24 * s), int(0.20 * s), int(0.27 * s), int(0.265 * s)], fill=220)
    dr.rectangle([int(0.24 * s), int(0.255 * s), int(0.36 * s), int(0.278 * s)], fill=220)
    dr.rectangle([int(0.33 * s), int(0.255 * s), int(0.36 * s), int(0.32 * s)], fill=220)
    dr.rectangle([int(0.24 * s), int(0.30 * s), int(0.36 * s), int(0.32 * s)], fill=220)
    # "6"
    dr.rectangle([int(0.39 * s), int(0.20 * s), int(0.51 * s), int(0.225 * s)], fill=220)
    dr.rectangle([int(0.39 * s), int(0.20 * s), int(0.42 * s), int(0.32 * s)], fill=220)
    dr.rectangle([int(0.39 * s), int(0.255 * s), int(0.51 * s), int(0.278 * s)], fill=220)
    dr.rectangle([int(0.48 * s), int(0.255 * s), int(0.51 * s), int(0.32 * s)], fill=220)
    dr.rectangle([int(0.39 * s), int(0.30 * s), int(0.51 * s), int(0.32 * s)], fill=220)
    st = np.asarray(im_s.filter(ImageFilter.GaussianBlur(1.2)), dtype=np.float32) / 255.0
    rgb = rgb * (1.0 - st[:, :, None] * 0.42) + np.array([48, 46, 44], dtype=np.float32) * (st[:, :, None] * 0.42)
    h -= st * 0.04

    shaded, ao, _ = height_shade(rgb, h, bump_strength=18.0, ao_strength=0.46, edge_wear=0.14, spec_strength=0.15)
    a = envmap_alpha(ao, h, base_alpha=244.0, matte_mask=matte, seed=134)
    save_tex("tel_hw2", shaded, a)


def build_tel_wl01() -> None:
    """Diagonal-braced alloy/concrete wall panel + vertical ribbed braided-conduit chase on left."""
    s = 1024
    rgb, h = make_metal_canvas(s, (96, 97, 94), seed=135, vertical_brush=True, grain_amp=7.0, mottle_amp=13.0, warm_grime=0.10)
    # Left open vertical conduit chase (x=0.0..0.14)
    m_ch = carve_rect_bevel(h, 0.0, 0.0, 0.135, 1.0, delta=-0.28, bevel_px=6)
    rgb = rgb * (1.0 - m_ch[:, :, None] * 0.72) + np.array([22, 24, 26], dtype=np.float32) * (m_ch[:, :, None] * 0.72)
    # 3 vertical braided steel pipes inside left chase
    yy, xx = np.mgrid[0:s, 0:s].astype(np.float32) / s
    for px in (0.032, 0.068, 0.104):
        d = np.abs(xx - px) / 0.015
        in_p = d < 1.0
        cyl = np.sqrt(np.clip(1.0 - d * d, 0.0, 1.0))
        h = np.where(in_p, h + cyl * 0.18, h)
        rgb = np.where(in_p[:, :, None], np.array([84, 88, 92], dtype=np.float32) * (0.45 + 0.75 * cyl[:, :, None]), rgb)
    # Horizontal cross-ties across conduit chase
    for ty in (0.14, 0.38, 0.62, 0.86):
        carve_rect_bevel(h, 0.0, ty, 0.135, ty + 0.022, delta=0.16, bevel_px=3)
    # Raised structural frame border around right panel (x=0.14..1.0)
    carve_rect_bevel(h, 0.135, 0.0, 0.165, 1.0, delta=0.10, bevel_px=4)
    carve_rect_bevel(h, 0.965, 0.0, 1.0, 1.0, delta=0.10, bevel_px=4)
    # Iconic diagonal structural brace grooves matching vanilla 1:1
    im_g = Image.new("L", (s, s), 0)
    dr = ImageDraw.Draw(im_g)
    dr.line([(int(0.16 * s), int(0.46 * s)), (int(0.97 * s), int(0.02 * s))], fill=255, width=18)
    dr.line([(int(0.55 * s), int(0.25 * s)), (int(0.55 * s), int(0.98 * s))], fill=255, width=16)
    dr.line([(int(0.55 * s), int(0.62 * s)), (int(0.97 * s), int(0.98 * s))], fill=255, width=18)
    dr.line([(int(0.16 * s), int(0.72 * s)), (int(0.55 * s), int(0.72 * s))], fill=255, width=14)
    dr.line([(int(0.36 * s), int(0.02 * s)), (int(0.36 * s), int(0.35 * s))], fill=255, width=14)
    groove = np.asarray(im_g.filter(ImageFilter.GaussianBlur(2.2)), dtype=np.float32) / 255.0
    h -= groove * 0.18
    rgb -= groove[:, :, None] * 16.0
    shaded, _, _ = height_shade(rgb, h, bump_strength=23.0, ao_strength=0.56, edge_wear=0.22, spec_strength=0.16, grime_drips=0.38, drip_seed=135)
    save_tex("tel_wl01", shaded)


def build_tel_hw7() -> None:
    """Deep twin-column 3-tier coffered steel bulkhead bays + central horizontal louvered vent."""
    s = 1024
    rgb, h = make_metal_canvas(s, (86, 86, 85), seed=137, vertical_brush=True, grain_amp=8.0, mottle_amp=11.0, warm_grime=0.14)
    matte = np.zeros((s, s), dtype=np.float32)
    # 3-tier coffered recessed bays on left (0.03..0.33) & right (0.67..0.97)
    for (x0, x1) in ((0.035, 0.325), (0.675, 0.965)):
        for (y0, y1) in ((0.035, 0.31), (0.355, 0.645), (0.69, 0.965)):
            m = carve_rect_bevel(h, x0, y0, x1, y1, delta=-0.16, bevel_px=12)
            rgb -= m[:, :, None] * 14.0
    # Center vertical column rails
    carve_vline(h, 0.37, width_px=5, depth=0.16)
    carve_vline(h, 0.63, width_px=5, depth=0.16)
    # Central recessed horizontal louvered vent (x=0.40..0.60, y=0.42..0.62)
    mv = carve_rect_bevel(h, 0.395, 0.415, 0.605, 0.625, delta=-0.24, bevel_px=8)
    matte = np.maximum(matte, mv)
    yy, xx = np.mgrid[0:s, 0:s].astype(np.float32) / s
    in_v = (xx >= 0.41) & (xx <= 0.59) & (yy >= 0.43) & (yy <= 0.61)
    slat = ((yy - 0.43) / 0.18) * 10.0
    frac = slat - np.floor(slat)
    h = np.where(in_v, h + np.where(frac < 0.65, 0.08 * (1.0 - frac / 0.65), -0.08), h)
    luma = np.where(frac < 0.65, 138.0 - 42.0 * (frac / 0.65), 24.0)
    rgb = np.where(in_v[:, :, None], luma[:, :, None], rgb)

    shaded, ao, _ = height_shade(rgb, h, bump_strength=18.0, ao_strength=0.45, edge_wear=0.15, spec_strength=0.16)
    a = envmap_alpha(ao, h, base_alpha=238.0, matte_mask=matte, seed=137)
    save_tex("tel_hw7", shaded, a)


def build_tel_wl12() -> None:
    """Brushed silver-pewter modular alloy wall tiles w/ crisp double burnt-rust horizontal stripe."""
    s = 1024
    rgb, h = make_metal_canvas(s, (138, 139, 138), seed=142, vertical_brush=True, grain_amp=7.5, mottle_amp=9.0, warm_grime=0.06)
    matte = np.zeros((s, s), dtype=np.float32)
    yy = np.arange(s, dtype=np.float32)[:, None] / s
    # Crisp double burnt-rust horizontal stripe (y=0.39..0.435 thin upper + y=0.458..0.635 thick lower)
    in_top = ((yy >= 0.390) & (yy <= 0.428)).astype(np.float32)
    in_bot = ((yy >= 0.456) & (yy <= 0.634)).astype(np.float32)
    st = np.clip(in_top + in_bot, 0.0, 1.0)
    # Crisp micro-chipped paint flaking right along straight rust stripe borders (zero smooth vector edge!)
    dist_st = np.minimum(
        np.minimum(np.abs(yy - 0.390), np.abs(yy - 0.428)),
        np.minimum(np.abs(yy - 0.456), np.abs(yy - 0.634)),
    )
    near_st = np.clip(1.0 - dist_st / 0.012, 0.0, 1.0)
    chip_st = periodic_noise(s, 143, 28.0, 260.0, 0.95)
    st = np.clip(st * (1.0 - near_st * np.clip((chip_st - 0.56) * 3.8, 0.0, 1.0)), 0.0, 1.0)
    grain = (rgb - 138.0) * 0.72
    pat_r = (periodic_noise(s, 144, 4.0, 44.0, 1.40) - 0.5) * 24.0
    rust = np.array([128, 66, 34], dtype=np.float32)[None, None, :] + grain + pat_r[:, :, None]
    rgb = rgb * (1.0 - st[:, :, None]) + rust * st[:, :, None]
    h += st * 0.015
    matte = np.maximum(matte, st * 0.90)
    # Crisp silver horizontal separator channels
    for yf in (0.388, 0.430, 0.454, 0.636):
        carve_hline(h, yf, width_px=5, depth=0.16)
    # Clean modular vertical & staggered horizontal panel joints
    for xf in (0.04, 0.28, 0.52, 0.76):
        carve_vline(h, xf, width_px=6, depth=0.20)
    carve_hline(h, 0.19, width_px=5, depth=0.16, x0_f=0.04, x1_f=0.52)
    carve_hline(h, 0.81, width_px=5, depth=0.16, x0_f=0.52, x1_f=1.0)
    carve_hline(h, 0.24, width_px=5, depth=0.16, x0_f=0.76, x1_f=1.0)

    shaded, ao, _ = height_shade(rgb, h, bump_strength=22.0, ao_strength=0.52, edge_wear=0.22, spec_strength=0.20, grime_drips=0.34, drip_seed=142)
    a = envmap_alpha(ao, h, base_alpha=192.0, matte_mask=matte, seed=142)
    save_tex("tel_wl12", shaded, a)


def build_tel_hdf() -> None:
    """Dark slate-olive Citadel door-frame surround w/ chamfered archway header & latch tracks."""
    s = 1024
    rgb, h = make_metal_canvas(s, (74, 76, 72), seed=145, vertical_brush=True, grain_amp=7.0, mottle_amp=9.0, warm_grime=0.12)
    # Upper header seam & chamfered doorway arch surround
    carve_hline(h, 0.19, width_px=5, depth=0.18)
    carve_hline(h, 0.82, width_px=4, depth=0.14)
    # Arch outline matching vanilla 1:1
    im_a = Image.new("L", (s, s), 0)
    dr = ImageDraw.Draw(im_a)
    arch = [(int(0.06 * s), int(0.99 * s)), (int(0.06 * s), int(0.36 * s)), (int(0.18 * s), int(0.24 * s)),
            (int(0.82 * s), int(0.24 * s)), (int(0.94 * s), int(0.36 * s)), (int(0.94 * s), int(0.99 * s))]
    dr.line(arch, fill=255, width=10)
    arch_m = np.asarray(im_a.filter(ImageFilter.GaussianBlur(1.5)), dtype=np.float32) / 255.0
    h -= arch_m * 0.18
    # Upper & side recessed mechanical latch vent bars
    for bx in (0.12, 0.44, 0.76):
        for i in range(3):
            vy = 0.04 + i * 0.036
            mv = carve_rect_bevel(h, bx, vy, bx + 0.06, vy + 0.018, delta=-0.16, bevel_px=2)
            rgb -= mv[:, :, None] * 26.0
    for sx in (0.04, 0.90):
        for i in range(3):
            vy = 0.45 + i * 0.042
            mv = carve_rect_bevel(h, sx, vy, sx + 0.05, vy + 0.020, delta=-0.16, bevel_px=2)
            rgb -= mv[:, :, None] * 26.0
    shaded, ao, _ = height_shade(rgb, h, bump_strength=17.0, ao_strength=0.42, edge_wear=0.14, spec_strength=0.14)
    a = envmap_alpha(ao, h, base_alpha=244.0, seed=145)
    save_tex("tel_hdf", shaded, a)


def build_tel_hw9() -> None:
    """Dark slate-olive twin vertical Citadel corridor locker/wall panels w/ bolt ladders & bottom vents."""
    s = 1024
    rgb, h = make_metal_canvas(s, (74, 76, 72), seed=149, vertical_brush=True, grain_amp=7.0, mottle_amp=9.0, warm_grime=0.12)
    for xf in (0.004, 0.498, 0.506, 0.996):
        carve_vline(h, xf, width_px=5, depth=0.20)
    carve_hline(h, 0.015, width_px=4, depth=0.14)
    carve_hline(h, 0.875, width_px=4, depth=0.14)
    for bx in (0.0, 0.50):
        carve_vline(h, bx + 0.045, width_px=4, depth=0.16, y0_f=0.02, y1_f=0.87)
        carve_vline(h, bx + 0.455, width_px=3, depth=0.12, y0_f=0.02, y1_f=0.87)
        for i in range(9):
            ny = 0.08 + i * 0.075
            carve_rect_bevel(h, bx + 0.065, ny, bx + 0.145, ny + 0.016, delta=-0.12, bevel_px=2)
        for i in range(3):
            vy = 0.90 + i * 0.025
            mv = carve_rect_bevel(h, bx + 0.21, vy, bx + 0.29, vy + 0.013, delta=-0.18, bevel_px=2)
            rgb -= mv[:, :, None] * 32.0
    shaded, ao, _ = height_shade(rgb, h, bump_strength=17.0, ao_strength=0.42, edge_wear=0.14, spec_strength=0.14)
    a = envmap_alpha(ao, h, base_alpha=246.0, seed=149)
    save_tex("tel_hw9", shaded, a)


def build_tel_dor14() -> None:
    """Iconic Citadel Station burnt-ochre octagonal sliding door, ribbed gunmetal frame & glowing lock keypad."""
    s = 1024
    rgb, h = make_metal_canvas(s, (78, 80, 78), seed=154, vertical_brush=True, grain_amp=7.5, mottle_amp=10.0, warm_grime=0.14)
    matte = np.zeros((s, s), dtype=np.float32)
    gloss = np.zeros((s, s), dtype=np.float32)

    # Top-left void corner & bottom-right dark trim matching exact vanilla UV cutout
    im_mask = Image.new("L", (s, s), 0)
    dr = ImageDraw.Draw(im_mask)
    dr.polygon([(0, 0), (int(0.56 * s), 0), (int(0.32 * s), int(0.18 * s)), (0, int(0.18 * s))], fill=255)
    dr.rectangle([int(0.92 * s), int(0.25 * s), s, s], fill=255)
    dark_void = np.asarray(im_mask, dtype=np.float32) / 255.0
    rgb *= (1.0 - dark_void[:, :, None] * 0.88)

    # Left vertical ribbed gunmetal doorframe (x=0.01..0.33, y=0.18..0.90)
    for xf in (0.04, 0.11, 0.18, 0.25, 0.31):
        carve_vline(h, xf, width_px=6, depth=0.18, y0_f=0.18, y1_f=0.90)
    for i in range(6):
        carve_rect_bevel(h, 0.055, 0.22 + i * 0.11, 0.10, 0.30 + i * 0.11, delta=-0.10, bevel_px=3)
    # Bottom-left ochre sill bar (x=0.01..0.33, y=0.90..0.99)
    msill = carve_rect_bevel(h, 0.01, 0.905, 0.325, 0.99, delta=0.08, bevel_px=5)
    rgb = rgb * (1.0 - msill[:, :, None]) + np.array([126, 68, 34], dtype=np.float32) * msill[:, :, None]

    # Iconic octagonal chamfered burnt-ochre/copper door leaf (x=0.34..0.91, y=0.18..0.94)
    leaf_pts = [
        (0.34, 0.31), (0.48, 0.18), (0.77, 0.18), (0.91, 0.31),
        (0.91, 0.935), (0.34, 0.935),
    ]
    leaf_m = draw_poly_height(s, leaf_pts, fill=1.0, blur_r=2.5)
    ochre_rgb, ochre_h = make_metal_canvas(s, (132, 72, 36), seed=155, vertical_brush=True, grain_amp=8.0, mottle_amp=12.0, warm_grime=0.18)
    rgb = rgb * (1.0 - leaf_m[:, :, None]) + ochre_rgb * leaf_m[:, :, None]
    h += leaf_m * 0.16 + (ochre_h - 0.5) * leaf_m
    # Recessed inner chamfered door panel & horizontal blast-seal chevron
    inner_pts = [
        (0.39, 0.34), (0.50, 0.23), (0.75, 0.23), (0.86, 0.34),
        (0.86, 0.89), (0.39, 0.89),
    ]
    inner_m = draw_poly_height(s, inner_pts, fill=1.0, blur_r=3.0)
    h -= inner_m * 0.08
    # Horizontal mid-door locking seam, rivet bolts & bare-steel edge-wear on chamfered ochre blast door
    carve_hline(h, 0.57, width_px=8, depth=0.24, x0_f=0.39, x1_f=0.86)
    carve_rect_bevel(h, 0.51, 0.45, 0.74, 0.56, delta=0.10, bevel_px=7)
    carve_rect_bevel(h, 0.44, 0.62, 0.81, 0.85, delta=-0.10, bevel_px=7)
    for (bx, by) in ((0.41, 0.36), (0.84, 0.36), (0.41, 0.87), (0.84, 0.87), (0.50, 0.25), (0.75, 0.25)):
        carve_bolt(h, rgb, bx, by, r_px=5.5, recessed=True)
    # Chipped bare-alloy wear along chamfered ochre door edges
    leaf_rim = np.clip((leaf_m - inner_m) * 1.4, 0.0, 1.0)
    rim_chip = np.clip((periodic_noise(s, 156, 22.0, 220.0, 0.95) - 0.52) * 3.4, 0.0, 1.0) * leaf_rim * 0.55
    rgb = rgb * (1.0 - rim_chip[:, :, None]) + np.array([154.0, 152.0, 146.0], dtype=np.float32) * rim_chip[:, :, None]
    gloss = np.maximum(gloss, leaf_m * 0.48)

    # Glowing blue-violet door lock keypad top-right (`x=0.84..0.985, y=0.03..0.24`)
    kp_m = carve_rect_bevel(h, 0.835, 0.025, 0.985, 0.235, delta=0.14, bevel_px=5)
    rgb = rgb * (1.0 - kp_m[:, :, None]) + np.array([28, 32, 42], dtype=np.float32) * kp_m[:, :, None]
    # Crisp glowing blue-violet screen + tiny green/red lock LEDs
    scr_m = carve_rect_bevel(h, 0.862, 0.095, 0.962, 0.185, delta=-0.08, bevel_px=3)
    rgb = rgb * (1.0 - scr_m[:, :, None]) + np.array([54, 68, 196], dtype=np.float32) * scr_m[:, :, None]
    gloss = np.maximum(gloss, scr_m * 0.95)
    im_kp = Image.fromarray(np.clip(rgb, 0, 222).astype(np.uint8), mode="RGB")
    dr_kp = ImageDraw.Draw(im_kp)
    dr_kp.ellipse([int(0.89 * s), int(0.115 * s), int(0.935 * s), int(0.165 * s)], fill=(96, 152, 220), outline=(170, 205, 224), width=2)
    for ki, col in enumerate(((64, 196, 98), (196, 148, 48), (196, 56, 48))):
        kx = int((0.868 + ki * 0.032) * s)
        dr_kp.rectangle([kx, int(0.200 * s), kx + int(0.020 * s), int(0.218 * s)], fill=col)
    rgb = np.asarray(im_kp, dtype=np.float32)

    shaded, ao, _ = height_shade(rgb, h, bump_strength=24.0, ao_strength=0.58, edge_wear=0.24, spec_strength=0.22, grime_drips=0.40, drip_seed=154)
    a = envmap_alpha(ao, h, base_alpha=222.0, matte_mask=matte, gloss_mask=gloss, seed=154)
    save_tex("tel_dor14", shaded, a)


# ============================================================================
# 3. CITADEL FLOORS, TRIMS, BEAMS & CEILINGS (19 Textures — 1024x1024)
# ============================================================================

def build_tel_tr07() -> None:
    """4 vertical brushed anodized light-silver aluminum trim strips (60,369 faces!)."""
    s = 1024
    rgb, h = make_metal_canvas(s, (140, 142, 143), seed=207, vertical_brush=True, grain_amp=6.5, mottle_amp=6.5, warm_grime=0.02)
    matte = np.zeros((s, s), dtype=np.float32)
    # 4 vertical satin aluminum trim columns separated by crisp dark beveled channels
    for xf in (0.005, 0.25, 0.50, 0.75, 0.995):
        carve_vline(h, xf, width_px=8, depth=0.22)
        xx = np.arange(s, dtype=np.float32) / s
        g = np.exp(-((np.minimum(np.abs(xx - xf), 1.0 - np.abs(xx - xf))) / 0.009) ** 2)
        matte = np.maximum(matte, g[None, :] * 0.95)
        rgb -= g[None, :, None] * 38.0
    # Subtle inner vertical highlight groove along each strip + crisp horizontal miter joints
    for i in range(4):
        cx = i * 0.25 + 0.125
        carve_rect_bevel(h, cx - 0.105, 0.0, cx + 0.105, 1.0, delta=0.04, bevel_px=6)
    carve_hline(h, 0.012, width_px=3, depth=0.10)
    carve_hline(h, 0.50, width_px=2, depth=0.07)
    carve_hline(h, 0.988, width_px=3, depth=0.10)

    shaded, ao, _ = height_shade(rgb, h, bump_strength=16.0, ao_strength=0.36, edge_wear=0.16, spec_strength=0.22)
    a = envmap_alpha(ao, h, base_alpha=198.0, matte_mask=matte, seed=207)
    save_tex("tel_tr07", shaded, a)


def build_tel_tr04() -> None:
    """Citadel architectural trim atlas: top/bottom olive hex-tile friezes + dark slate-blue ribbed console band."""
    s = 1024
    rgb, h = make_metal_canvas(s, (96, 98, 86), seed=204, vertical_brush=False, grain_amp=6.5, mottle_amp=9.0, warm_grime=0.08)
    # Top & bottom olive hexagonal-tile frieze borders (y=0..0.24 & y=0.76..1.0)
    im_hex = Image.new("L", (s, s), 0)
    dr = ImageDraw.Draw(im_hex)
    r_hex = int(0.115 * s)
    for row_y in (0.115, 0.885):
        cy = int(row_y * s)
        for k in range(-1, 6):
            cx = int((k * 0.22 + 0.06) * s)
            pts = [(cx + int(r_hex * math.cos(math.radians(60 * a + 30))), cy + int(r_hex * math.sin(math.radians(60 * a + 30)))) for a in range(6)]
            dr.polygon(pts, outline=255, width=6)
    hex_g = np.asarray(im_hex.filter(ImageFilter.GaussianBlur(1.4)), dtype=np.float32) / 255.0
    h -= hex_g * 0.16
    rgb -= hex_g[:, :, None] * 18.0
    # Central top embossed hex medallion
    im_med = Image.new("L", (s, s), 0)
    drm = ImageDraw.Draw(im_med)
    pts_m = [(int(0.50 * s + 0.07 * s * math.cos(math.radians(60 * a + 30))), int(0.115 * s + 0.07 * s * math.sin(math.radians(60 * a + 30)))) for a in range(6)]
    drm.polygon(pts_m, fill=255)
    h += (np.asarray(im_med.filter(ImageFilter.GaussianBlur(2.5)), dtype=np.float32) / 255.0) * 0.10

    # Middle dark slate-blue ribbed architectural console band (y=0.24..0.76)
    m_mid = carve_rect_bevel(h, 0.0, 0.24, 1.0, 0.76, delta=-0.10, bevel_px=6)
    slate_rgb, slate_h = make_metal_canvas(s, (56, 60, 74), seed=205, vertical_brush=True, grain_amp=7.0, mottle_amp=8.0)
    rgb = rgb * (1.0 - m_mid[:, :, None]) + slate_rgb * m_mid[:, :, None]
    h += (slate_h - 0.5) * m_mid
    # Lighter riveted belt strip across lower-middle (y=0.52..0.64)
    m_belt = carve_rect_bevel(h, 0.0, 0.52, 1.0, 0.645, delta=0.10, bevel_px=5)
    rgb = rgb * (1.0 - m_belt[:, :, None] * 0.75) + np.array([104, 106, 112], dtype=np.float32) * (m_belt[:, :, None] * 0.75)
    for xf in (0.12, 0.25, 0.37, 0.50, 0.63, 0.75, 0.88):
        carve_vline(h, xf, width_px=4, depth=0.14, y0_f=0.24, y1_f=0.76)
    # 2 recessed square horizontal louver grilles in upper slate band (`x=0.43..0.57` & `0.81..0.91`)
    yy, xx = np.mgrid[0:s, 0:s].astype(np.float32) / s
    for (gx0, gx1) in ((0.43, 0.57), (0.81, 0.90), (0.10, 0.19)):
        carve_rect_bevel(h, gx0, 0.32, gx1, 0.47, delta=-0.18, bevel_px=5)
        in_g = (xx >= gx0 + 0.01) & (xx <= gx1 - 0.01) & (yy >= 0.33) & (yy <= 0.46)
        slat = ((yy - 0.33) / 0.13) * 8.0
        frac = slat - np.floor(slat)
        rgb = np.where(in_g[:, :, None], np.where(frac[:, :, None] < 0.58, 68.0, 22.0), rgb)

    shaded, _, _ = height_shade(rgb, h, bump_strength=24.0, ao_strength=0.56, edge_wear=0.22, spec_strength=0.20, grime_drips=0.34, drip_seed=204)
    save_tex("tel_tr04", shaded)


def build_tel_tr02() -> None:
    """Dark gunmetal structural floor/wall runner channel w/ textured pewter top/bottom rails."""
    s = 1024
    rgb, h = make_metal_canvas(s, (72, 73, 72), seed=202, vertical_brush=False, grain_amp=7.0, mottle_amp=10.0, warm_grime=0.12)
    # Top & bottom textured metallic border rails (y=0..0.22 & y=0.78..1.0)
    carve_rect_bevel(h, 0.0, 0.02, 1.0, 0.21, delta=0.08, bevel_px=5)
    carve_rect_bevel(h, 0.0, 0.79, 1.0, 0.98, delta=0.08, bevel_px=5)
    # Deep dark gunmetal central structural trough (y=0.22..0.78)
    m_tr = carve_rect_bevel(h, 0.0, 0.22, 1.0, 0.78, delta=-0.22, bevel_px=8)
    rgb = rgb * (1.0 - m_tr[:, :, None] * 0.62) + np.array([34, 35, 37], dtype=np.float32) * (m_tr[:, :, None] * 0.62)
    # Precision parallel machined guide ribs inside trough
    for yf in (0.31, 0.42, 0.58, 0.69):
        carve_hline(h, yf, width_px=5, depth=0.14)
    # Tapered central recessed chevron channel
    taper = draw_poly_height(s, [(0.02, 0.44), (0.72, 0.46), (0.86, 0.50), (0.72, 0.54), (0.02, 0.56)], fill=-0.10, blur_r=3.0)
    h += taper
    # Side lock pins
    for yf in (0.25, 0.75):
        for xf in (0.03, 0.97):
            carve_bolt(h, rgb, xf, yf, r_px=7.0, recessed=True)
    shaded, _, _ = height_shade(rgb, h, bump_strength=17.0, ao_strength=0.46, edge_wear=0.14, spec_strength=0.16)
    save_tex("tel_tr02", shaded)


def build_tel_tr01() -> None:
    """Horizontal stacked olive-alloy conduit & architectural trim moldings w/ staggered clamps (8x over 128px)."""
    s = 1024
    rgb, h = make_metal_canvas(s, (92, 95, 84), seed=201, vertical_brush=False, grain_amp=7.0, mottle_amp=8.0, warm_grime=0.10)
    # 4 heavy ribbed architectural molding tiers across Y
    for i in range(4):
        y0 = i * 0.25
        # Bright top flange rail
        carve_rect_bevel(h, 0.0, y0 + 0.015, 1.0, y0 + 0.095, delta=0.10, bevel_px=4)
        # Deep dark shadow groove
        mg = carve_rect_bevel(h, 0.0, y0 + 0.105, 1.0, y0 + 0.155, delta=-0.24, bevel_px=4)
        rgb -= mg[:, :, None] * 46.0
        # Secondary thin anodized metallic rib
        carve_rect_bevel(h, 0.0, y0 + 0.165, 1.0, y0 + 0.220, delta=0.06, bevel_px=3)
        carve_hline(h, y0 + 0.235, width_px=5, depth=0.18)
        # Staggered tiny steel mounting bracket clamps
        cx = 0.45 + (i % 2) * 0.06
        carve_rect_bevel(h, cx, y0 + 0.06, cx + 0.045, y0 + 0.17, delta=0.12, bevel_px=3)
    shaded, _, _ = height_shade(rgb, h, bump_strength=24.0, ao_strength=0.56, edge_wear=0.22, spec_strength=0.22, grime_drips=0.36, drip_seed=201)
    save_tex("tel_tr01", shaded)


def _build_hbms(name: str, base_col: tuple[float, float, float], seed: int, with_envmap: bool) -> None:
    """Heavy industrial riveted Citadel docking-bay structural I-beam / girder web plating."""
    s = 1024
    rgb, h = make_metal_canvas(s, base_col, seed=seed, vertical_brush=True, grain_amp=8.5, mottle_amp=12.0, warm_grime=0.22)
    # Parallel vertical girder flange channels
    for xf in (0.04, 0.18, 0.34, 0.50, 0.66, 0.82, 0.96):
        carve_vline(h, xf, width_px=5, depth=0.18)
    # Horizontal cross-brace stiffeners & weld joints
    for yf in (0.12, 0.34, 0.58, 0.80):
        carve_hline(h, yf, width_px=4, depth=0.14)
    # Machined rivet rows & rectangular slotted girder access notches
    for bx in (0.11, 0.42, 0.74):
        for by in (0.20, 0.46, 0.68, 0.90):
            carve_rect_bevel(h, bx - 0.03, by - 0.025, bx + 0.03, by + 0.025, delta=-0.16, bevel_px=3)
    for xf in (0.07, 0.21, 0.37, 0.53, 0.69, 0.85):
        for k in range(12):
            carve_bolt(h, rgb, xf, 0.04 + k * 0.08, r_px=3.5, recessed=False)
    shaded, ao, _ = height_shade(rgb, h, bump_strength=24.0, ao_strength=0.58, edge_wear=0.22, spec_strength=0.20, grime_drips=0.42, drip_seed=seed)
    if with_envmap:
        a = envmap_alpha(ao, h, base_alpha=236.0, seed=seed)
        save_tex(name, shaded, a)
    else:
        save_tex(name, shaded)


def build_tel_hbms() -> None:
    _build_hbms("tel_hbms", (64, 65, 56), seed=210, with_envmap=True)


def build_tel_hbms3() -> None:
    _build_hbms("tel_hbms3", (32, 33, 28), seed=211, with_envmap=False)


def build_tel_hcl1() -> None:
    """Brushed modular asymmetric Citadel ceiling plates (`CM_baremetal`)."""
    s = 1024
    rgb, h = make_metal_canvas(s, (88, 90, 87), seed=212, vertical_brush=True, grain_amp=7.0, mottle_amp=9.0, warm_grime=0.08)
    carve_vline(h, 0.625, width_px=5, depth=0.18)
    carve_hline(h, 0.25, width_px=4, depth=0.14)
    carve_hline(h, 0.75, width_px=5, depth=0.18)
    carve_vline(h, 0.005, width_px=4, depth=0.14)
    # Subtle micro-perforated acoustic band inside larger ceiling tile
    carve_rect_bevel(h, 0.04, 0.29, 0.59, 0.71, delta=0.03, bevel_px=6)
    for bx in (0.06, 0.57, 0.66, 0.96):
        for by in (0.06, 0.22, 0.29, 0.71, 0.79, 0.95):
            carve_bolt(h, rgb, bx, by, r_px=4.0, recessed=True)
    shaded, ao, _ = height_shade(rgb, h, bump_strength=16.0, ao_strength=0.40, edge_wear=0.12, spec_strength=0.14)
    a = envmap_alpha(ao, h, base_alpha=244.0, seed=212)
    save_tex("tel_hcl1", shaded, a)


def build_tel_hcl2() -> None:
    """Twin hinged steel maintenance ceiling hatches (8x over 128px, `CM_baremetal`)."""
    s = 1024
    rgb, h = make_metal_canvas(s, (86, 85, 80), seed=213, vertical_brush=True, grain_amp=8.0, mottle_amp=12.0, warm_grime=0.14)
    # Outer dark border rail top & bottom
    carve_rect_bevel(h, 0.0, 0.0, 1.0, 0.045, delta=-0.16, bevel_px=4)
    carve_rect_bevel(h, 0.0, 0.955, 1.0, 1.0, delta=-0.16, bevel_px=4)
    # Twin hinged vertical hatch doors split at x=0.50
    carve_vline(h, 0.50, width_px=7, depth=0.22)
    carve_rect_bevel(h, 0.03, 0.065, 0.475, 0.935, delta=0.07, bevel_px=8)
    carve_rect_bevel(h, 0.525, 0.065, 0.97, 0.935, delta=0.07, bevel_px=8)
    # Heavy machined hinges along center split (y=0.24 & y=0.76)
    for hy in (0.23, 0.75):
        carve_rect_bevel(h, 0.46, hy, 0.54, hy + 0.045, delta=0.14, bevel_px=4)
        carve_bolt(h, rgb, 0.475, hy + 0.022, r_px=4.5, recessed=True)
        carve_bolt(h, rgb, 0.525, hy + 0.022, r_px=4.5, recessed=True)
    shaded, ao, _ = height_shade(rgb, h, bump_strength=17.0, ao_strength=0.42, edge_wear=0.14, spec_strength=0.16)
    a = envmap_alpha(ao, h, base_alpha=240.0, seed=213)
    save_tex("tel_hcl2", shaded, a)


def build_tel_hcl3() -> None:
    """Deep dark corrugated steel ceiling ducts & parallel overhead conduit pipes."""
    s = 1024
    rgb, h = make_metal_canvas(s, (50, 51, 52), seed=214, vertical_brush=False, grain_amp=7.5, mottle_amp=9.0, warm_grime=0.12)
    yy, xx = np.mgrid[0:s, 0:s].astype(np.float32) / s
    # Corrugated dark steel horizontal ribbing across entire background
    rib = np.sin(yy * 2.0 * math.pi * 24.0)
    h += rib * 0.06
    rgb *= (0.86 + 0.24 * (0.5 + 0.5 * rib))[:, :, None]
    # Heavy raised cylindrical conduit pipes across ceiling
    for py, pr in ((0.14, 0.042), (0.36, 0.052), (0.62, 0.045), (0.86, 0.048)):
        d = np.abs(yy - py) / pr
        in_p = d < 1.0
        cyl = np.sqrt(np.clip(1.0 - d * d, 0.0, 1.0))
        h = np.where(in_p, 0.52 + cyl * 0.24, h)
        rgb = np.where(in_p[:, :, None], np.array([76, 78, 80], dtype=np.float32) * (0.45 + 0.72 * cyl[:, :, None]), rgb)
    # Cross-pipe vertical collar clamps
    for cx, y0, y1 in ((0.30, 0.0, 0.44), (0.62, 0.0, 0.24), (0.46, 0.52, 1.0)):
        carve_rect_bevel(h, cx - 0.03, y0, cx + 0.03, y1, delta=0.14, bevel_px=4)
    shaded, _, _ = height_shade(rgb, h, bump_strength=18.0, ao_strength=0.48, edge_wear=0.14, spec_strength=0.16)
    save_tex("tel_hcl3", shaded)


def build_tel_fl01() -> None:
    """Warm olive-grey interlocking hexagonal-corner Citadel station floor tiles."""
    s = 1024
    rgb, h = make_metal_canvas(s, (92, 90, 82), seed=221, vertical_brush=True, grain_amp=6.0, mottle_amp=8.0, warm_grime=0.08)
    # Exact 1:1 interlocking architectural slab seams: top/bottom chamfered strips + 2 tall central tiles
    im_s = Image.new("L", (s, s), 0)
    dr = ImageDraw.Draw(im_s)
    # Horizontal top/bottom tile lines
    dr.line([(0, int(0.18 * s)), (s, int(0.18 * s))], fill=255, width=7)
    dr.line([(0, int(0.82 * s)), (s, int(0.82 * s))], fill=255, width=7)
    # Vertical joints
    for xf in (0.005, 0.24, 0.50, 0.76, 0.995):
        dr.line([(int(xf * s), int(0.18 * s)), (int(xf * s), int(0.82 * s))], fill=255, width=6)
    # Chamfered hexagonal corner cuts at top & bottom borders
    for cx in (0.0, 0.50, 1.0):
        dr.line([(int((cx - 0.14) * s), 0), (int((cx - 0.22) * s), int(0.18 * s))], fill=255, width=6)
        dr.line([(int((cx + 0.14) * s), 0), (int((cx + 0.22) * s), int(0.18 * s))], fill=255, width=6)
        dr.line([(int((cx - 0.22) * s), int(0.82 * s)), (int((cx - 0.14) * s), s)], fill=255, width=6)
        dr.line([(int((cx + 0.22) * s), int(0.82 * s)), (int((cx + 0.14) * s), s)], fill=255, width=6)
    seam = np.asarray(im_s.filter(ImageFilter.GaussianBlur(1.4)), dtype=np.float32) / 255.0
    h -= seam * 0.16
    rgb -= seam[:, :, None] * 16.0
    # Slight raised inner bevel on the two central walkway tiles
    carve_rect_bevel(h, 0.265, 0.21, 0.475, 0.79, delta=0.04, bevel_px=6)
    carve_rect_bevel(h, 0.525, 0.21, 0.735, 0.79, delta=0.04, bevel_px=6)
    shaded, _, _ = height_shade(rgb, h, bump_strength=22.0, ao_strength=0.54, edge_wear=0.18, spec_strength=0.16, grime_drips=0.24, drip_seed=221)
    save_tex("tel_fl01", shaded)


def build_tel_fl02() -> None:
    """Crisp 3D-shaded diagonal diamond steel floor grate inside mitered brushed-steel frame (8x over 128px)."""
    s = 1024
    rgb, h = make_metal_canvas(s, (108, 110, 112), seed=222, vertical_brush=False, grain_amp=7.0, mottle_amp=6.0)
    matte = np.zeros((s, s), dtype=np.float32)
    gloss = np.zeros((s, s), dtype=np.float32)

    yy, xx = np.mgrid[0:s, 0:s].astype(np.float32) / s
    # Mitered outer brushed-steel perimeter frame (border = 5.5%)
    b = 0.055
    in_grate = (xx >= b) & (xx <= 1.0 - b) & (yy >= b) & (yy <= 1.0 - b)
    # 45-degree diagonal diamond steel mesh bars inside frame
    u = (xx + yy) * 18.0
    v = (xx - yy) * 18.0
    du = np.abs((u - np.floor(u)) - 0.5)
    dv = np.abs((v - np.floor(v)) - 0.5)
    bar_d = np.minimum(du, dv)
    # Smooth metallic bar profile vs deep dark sub-floor pit
    is_bar = np.clip((0.185 - bar_d) / 0.055, 0.0, 1.0)
    # Slight raised diamond intersection studs
    stud = np.clip((0.20 - np.sqrt(du * du + dv * dv)) / 0.06, 0.0, 1.0)
    bar_h = 0.30 + is_bar * 0.24 + stud * 0.06
    # Subtle depth vignette near inner edge of frame
    edge_d = np.minimum(np.minimum(xx - b, 1.0 - b - xx), np.minimum(yy - b, 1.0 - b - yy))
    frame_ao = np.clip(edge_d / 0.045, 0.28, 1.0)
    grate_luma = (16.0 + is_bar * 104.0 + stud * 22.0) * frame_ao

    h = np.where(in_grate, bar_h, h + 0.14)
    rgb = np.where(in_grate[:, :, None], grate_luma[:, :, None], rgb)
    matte = np.where(in_grate & (is_bar < 0.35), 1.0, matte)
    gloss = np.where((~in_grate) | (is_bar > 0.7), 0.55, gloss)
    # Mitered corner seam lines on outer frame
    for x0, y0, x1, y1 in ((0, 0, b, b), (1, 0, 1 - b, b), (0, 1, b, 1 - b), (1, 1, 1 - b, 1 - b)):
        im_m = Image.new("L", (s, s), 0)
        ImageDraw.Draw(im_m).line([(int(x0 * s), int(y0 * s)), (int(x1 * s), int(y1 * s))], fill=255, width=5)
        h -= (np.asarray(im_m, dtype=np.float32) / 255.0) * 0.14

    shaded, ao, _ = height_shade(rgb, h, bump_strength=18.0, ao_strength=0.45, edge_wear=0.18, spec_strength=0.22)
    a = envmap_alpha(ao, h, base_alpha=226.0, matte_mask=matte, gloss_mask=gloss, seed=222)
    save_tex("tel_fl02", shaded, a)


def build_tel_fl04() -> None:
    """Heavy dark charcoal speckled basalt-alloy Citadel floor slab w/ octagonal center inlay."""
    s = 1024
    rgb, h = make_metal_canvas(s, (70, 68, 66), seed=224, vertical_brush=False, grain_amp=8.0, mottle_amp=13.0, warm_grime=0.10)
    # Fine speckled terrazzo/duracrete mineral grain
    speck = periodic_noise(s, 225, 32.0, 220.0, 0.95) - 0.5
    rgb += speck[:, :, None] * 18.0
    h += speck * 0.025
    # Border tile joints (y=0.15, 0.85; x=0.15, 0.85) + octagonal center inlay matching vanilla 1:1
    carve_hline(h, 0.15, width_px=5, depth=0.17)
    carve_hline(h, 0.85, width_px=5, depth=0.17)
    carve_vline(h, 0.15, width_px=5, depth=0.17, y0_f=0.0, y1_f=0.15)
    carve_vline(h, 0.85, width_px=5, depth=0.17, y0_f=0.0, y1_f=0.15)
    carve_vline(h, 0.15, width_px=5, depth=0.17, y0_f=0.85, y1_f=1.0)
    carve_vline(h, 0.85, width_px=5, depth=0.17, y0_f=0.85, y1_f=1.0)
    carve_vline(h, 0.50, width_px=4, depth=0.14, y0_f=0.0, y1_f=0.15)
    carve_vline(h, 0.50, width_px=4, depth=0.14, y0_f=0.85, y1_f=1.0)
    # Octagonal recessed center inlay frame
    im_oct = Image.new("L", (s, s), 0)
    dr = ImageDraw.Draw(im_oct)
    oct_pts = [
        (0.24, 0.17), (0.76, 0.17), (0.86, 0.27), (0.86, 0.73),
        (0.76, 0.83), (0.24, 0.83), (0.14, 0.73), (0.14, 0.27),
    ]
    dr.polygon([(int(x * s), int(y * s)) for x, y in oct_pts], outline=255, width=7)
    oct_g = np.asarray(im_oct.filter(ImageFilter.GaussianBlur(1.4)), dtype=np.float32) / 255.0
    h -= oct_g * 0.16
    rgb -= oct_g[:, :, None] * 14.0
    shaded, _, _ = height_shade(rgb, h, bump_strength=23.0, ao_strength=0.56, edge_wear=0.18, spec_strength=0.16, grime_drips=0.26, drip_seed=224)
    save_tex("tel_fl04", shaded)


def build_tel_fl05() -> None:
    """Warm pewter interlocking chamfered walkway slats w/ 3 horizontal recessed grip bays."""
    s = 1024
    rgb, h = make_metal_canvas(s, (94, 96, 91), seed=225, vertical_brush=False, grain_amp=6.5, mottle_amp=8.5, warm_grime=0.06)
    carve_vline(h, 0.135, width_px=5, depth=0.18)
    carve_vline(h, 0.865, width_px=5, depth=0.18)
    for yf in (0.005, 0.25, 0.50, 0.75, 0.995):
        carve_hline(h, yf, width_px=4, depth=0.15)
    # 3 chamfered hexagonal-pill traction inlays down the walkway center
    for cy in (0.25, 0.50, 0.75):
        pts = [
            (0.24, cy - 0.065), (0.76, cy - 0.065), (0.81, cy),
            (0.76, cy + 0.065), (0.24, cy + 0.065), (0.19, cy),
        ]
        m = draw_poly_height(s, pts, fill=1.0, blur_r=2.5)
        h += m * 0.07
        im_o = Image.new("L", (s, s), 0)
        ImageDraw.Draw(im_o).polygon([(int(x * s), int(y * s)) for x, y in pts], outline=255, width=6)
        seam = np.asarray(im_o.filter(ImageFilter.GaussianBlur(1.2)), dtype=np.float32) / 255.0
        h -= seam * 0.16
        rgb -= seam[:, :, None] * 14.0
    shaded, _, _ = height_shade(rgb, h, bump_strength=16.0, ao_strength=0.40, edge_wear=0.13, spec_strength=0.12)
    save_tex("tel_fl05", shaded)


def build_tel_fl06() -> None:
    """Warm taupe-grey heavy bolted deck plates w/ 4 horizontal recessed I-bar channels."""
    s = 1024
    rgb, h = make_metal_canvas(s, (94, 89, 84), seed=226, vertical_brush=False, grain_amp=6.5, mottle_amp=9.0, warm_grime=0.08)
    carve_vline(h, 0.115, width_px=5, depth=0.17)
    carve_vline(h, 0.885, width_px=5, depth=0.17)
    for i in range(4):
        y0 = i * 0.25
        carve_hline(h, y0 + 0.004, width_px=5, depth=0.17)
        # Recessed horizontal I-beam tread bar across plate
        m = carve_rect_bevel(h, 0.145, y0 + 0.045, 0.855, y0 + 0.205, delta=-0.06, bevel_px=6)
        rgb -= m[:, :, None] * 6.0
        carve_rect_bevel(h, 0.22, y0 + 0.095, 0.78, y0 + 0.155, delta=0.08, bevel_px=5)
        for bx in (0.165, 0.835):
            carve_bolt(h, rgb, bx, y0 + 0.125, r_px=5.0, recessed=True)
    shaded, _, _ = height_shade(rgb, h, bump_strength=16.0, ao_strength=0.40, edge_wear=0.12, spec_strength=0.12)
    save_tex("tel_fl06", shaded)


def build_tel_fl08() -> None:
    """Brushed stainless-steel square panel in crisp mitered bevel frame (8x over 128px, `CM_baremetal`)."""
    s = 1024
    rgb, h = make_metal_canvas(s, (140, 141, 142), seed=228, vertical_brush=True, grain_amp=8.5, mottle_amp=7.0)
    matte = np.zeros((s, s), dtype=np.float32)
    gloss = np.full((s, s), 0.35, dtype=np.float32)
    # Recessed mitered outer frame groove + raised brushed steel inner plate
    carve_rect_bevel(h, 0.0, 0.0, 1.0, 1.0, delta=0.0, bevel_px=2)
    carve_vline(h, 0.036, width_px=6, depth=0.18, y0_f=0.036, y1_f=0.964)
    carve_vline(h, 0.964, width_px=6, depth=0.18, y0_f=0.036, y1_f=0.964)
    carve_hline(h, 0.036, width_px=6, depth=0.18, x0_f=0.036, x1_f=0.964)
    carve_hline(h, 0.964, width_px=6, depth=0.18, x0_f=0.036, x1_f=0.964)
    carve_rect_bevel(h, 0.048, 0.048, 0.952, 0.952, delta=0.07, bevel_px=10)
    # Corner miter joints
    im_m = Image.new("L", (s, s), 0)
    dr = ImageDraw.Draw(im_m)
    b = int(0.042 * s)
    for x0, y0, x1, y1 in ((0, 0, b, b), (s, 0, s - b, b), (0, s, b, s - b), (s, s, s - b, s - b)):
        dr.line([(x0, y0), (x1, y1)], fill=255, width=5)
    h -= (np.asarray(im_m, dtype=np.float32) / 255.0) * 0.14
    shaded, ao, _ = height_shade(rgb, h, bump_strength=15.0, ao_strength=0.38, edge_wear=0.18, spec_strength=0.22)
    a = envmap_alpha(ao, h, base_alpha=204.0, matte_mask=matte, gloss_mask=gloss, seed=228)
    save_tex("tel_fl08", shaded, a)


def build_tel_hf1() -> None:
    """Heavy worn gunmetal-steel 24x24 industrial square mesh floor grating (`201tel` / `202tel` deck!)."""
    s = 1024
    rgb, h = make_metal_canvas(s, (92, 90, 86), seed=231, vertical_brush=False, grain_amp=11.0, mottle_amp=14.0, warm_grime=0.22)
    yy, xx = np.mgrid[0:s, 0:s].astype(np.float32) / s
    n_cells = 24
    ux = (xx * n_cells) % 1.0
    uy = (yy * n_cells) % 1.0
    dx = np.minimum(ux, 1.0 - ux)
    dy = np.minimum(uy, 1.0 - uy)
    bar_d = np.minimum(dx, dy)
    # Crisp raised steel bars + deep oily industrial sub-floor holes
    is_bar = np.clip((0.155 - bar_d) / 0.042, 0.0, 1.0)
    ridge = np.clip((0.080 - bar_d) / 0.080, 0.0, 1.0)
    # Realistic deck traffic wear & subtle oil staining across grating panels
    traffic = 0.78 + 0.34 * periodic_noise(s, 232, 2.0, 18.0, 1.45)
    h = 0.18 + is_bar * 0.36 + ridge * 0.09 + (h - 0.5) * 0.45
    pit_col = np.array([15, 16, 17], dtype=np.float32)[None, None, :]
    bar_col = (rgb + ridge[:, :, None] * 20.0) * traffic[:, :, None]
    out_rgb = pit_col * (1.0 - is_bar[:, :, None]) + bar_col * is_bar[:, :, None]
    shaded, _, _ = height_shade(out_rgb, h, bump_strength=19.0, ao_strength=0.48, edge_wear=0.14, spec_strength=0.18)
    save_tex("tel_hf1", shaded)


def build_tel_hf2() -> None:
    """Cool blue-pewter ribbed docking-bay tread deck plates (`CM_baremetal`)."""
    s = 1024
    rgb, h = make_metal_canvas(s, (88, 92, 92), seed=233, vertical_brush=False, grain_amp=7.5, mottle_amp=9.0, warm_grime=0.08)
    # 2x2 split bolted heavy deck plates
    carve_vline(h, 0.50, width_px=7, depth=0.22)
    carve_hline(h, 0.50, width_px=7, depth=0.22)
    carve_vline(h, 0.005, width_px=5, depth=0.16)
    carve_hline(h, 0.005, width_px=5, depth=0.16)
    # Fine horizontal anti-slip deck tread ribs across all 4 quadrants
    yy = np.arange(s, dtype=np.float32)[:, None] / s
    tread = np.sin(yy * 2.0 * math.pi * 32.0)
    h += tread * 0.032
    # Corner recessed tie-down bolts in each quadrant
    for qx in (0.0, 0.50):
        for qy in (0.0, 0.50):
            for bx in (qx + 0.045, qx + 0.455):
                for by in (qy + 0.045, qy + 0.455):
                    carve_bolt(h, rgb, bx, by, r_px=6.5, recessed=True)
    shaded, ao, _ = height_shade(rgb, h, bump_strength=17.0, ao_strength=0.42, edge_wear=0.15, spec_strength=0.18)
    a = envmap_alpha(ao, h, base_alpha=226.0, seed=233)
    save_tex("tel_hf2", shaded, a)


def build_tel_hf5() -> None:
    """Weathered docking-pad steel/duracrete deck tile w/ chipped yellow-ochre Aurebesh landing bay stencil."""
    s = 1024
    rgb, h = make_metal_canvas(s, (88, 90, 88), seed=235, vertical_brush=True, grain_amp=9.0, mottle_amp=14.0, warm_grime=0.14)
    # Heavy 2x2 landing-pad steel expansion joints
    carve_vline(h, 0.60, width_px=6, depth=0.20)
    carve_hline(h, 0.60, width_px=6, depth=0.20)
    carve_vline(h, 0.01, width_px=5, depth=0.16)
    carve_hline(h, 0.01, width_px=5, depth=0.16)
    # Large weathered yellow-ochre Aurebesh docking-bay numeral/chevron stencil (1:1 vanilla placement)
    im_st = Image.new("L", (s, s), 0)
    dr = ImageDraw.Draw(im_st)
    # Bold iconic geometric docking-pad stencil matching vanilla yellow-ochre glyph shape
    dr.rectangle([int(0.05 * s), int(0.04 * s), int(0.92 * s), int(0.22 * s)], fill=255)
    dr.rectangle([int(0.05 * s), int(0.04 * s), int(0.24 * s), int(0.96 * s)], fill=255)
    dr.rectangle([int(0.05 * s), int(0.78 * s), int(0.92 * s), int(0.96 * s)], fill=255)
    dr.rectangle([int(0.74 * s), int(0.04 * s), int(0.92 * s), int(0.96 * s)], fill=255)
    dr.rectangle([int(0.24 * s), int(0.42 * s), int(0.62 * s), int(0.58 * s)], fill=255)
    # Cut interior negative space matching vanilla C-bracket / Aurebesh bay mark
    dr.rectangle([int(0.24 * s), int(0.22 * s), int(0.74 * s), int(0.42 * s)], fill=0)
    dr.rectangle([int(0.24 * s), int(0.58 * s), int(0.74 * s), int(0.78 * s)], fill=0)
    dr.rectangle([int(0.56 * s), int(0.04 * s), int(0.74 * s), int(0.22 * s)], fill=0)
    stencil = np.asarray(im_st.filter(ImageFilter.GaussianBlur(1.5)), dtype=np.float32) / 255.0
    # Thruster/boot paint chipping along edges & joints
    chip = periodic_noise(s, 236, 8.0, 96.0, 1.35)
    paint = np.clip(stencil * np.clip((chip - 0.24) * 2.4, 0.0, 1.0), 0.0, 1.0)
    ochre = np.array([154, 98, 22], dtype=np.float32)[None, None, :] + (rgb - 89.0) * 0.45
    rgb = rgb * (1.0 - paint[:, :, None] * 0.88) + ochre * (paint[:, :, None] * 0.88)
    shaded, _, _ = height_shade(rgb, h, bump_strength=17.0, ao_strength=0.42, edge_wear=0.14, spec_strength=0.12)
    save_tex("tel_hf5", shaded)


def build_tel_hl2() -> None:
    """Circular frosted cyan-white ribbed Citadel bulkhead/ceiling dome luminaire in bolted dark frame."""
    s = 1024
    rgb, h = make_metal_canvas(s, (54, 62, 66), seed=238, vertical_brush=True, grain_amp=7.5, mottle_amp=9.0)
    yy, xx = np.mgrid[0:s, 0:s].astype(np.float32) / s
    dx, dy = xx - 0.5, yy - 0.5
    r = np.sqrt(dx * dx + dy * dy)
    # Outer square housing seam & 8 perimeter bolts
    carve_rect_bevel(h, 0.02, 0.02, 0.98, 0.98, delta=0.06, bevel_px=6)
    for bx in (0.08, 0.50, 0.92):
        for by in (0.08, 0.50, 0.92):
            if not (bx == 0.50 and by == 0.50):
                carve_bolt(h, rgb, bx, by, r_px=9.0, recessed=True)
    # Heavy metallic circular bezel ring (`r = 0.38..0.44`)
    ring = np.clip(1.0 - np.abs(r - 0.405) / 0.038, 0.0, 1.0)
    h += ring * 0.18
    rgb = rgb * (1.0 - ring[:, :, None] * 0.5) + np.array([96, 108, 114], dtype=np.float32) * (ring[:, :, None] * 0.5)
    # Glowing frosted cyan-white vertical-ribbed diffuser lens (`r < 0.375`, bloom-safe <= 212!)
    in_lens = r < 0.375
    radial = np.clip(1.0 - (r / 0.375) ** 1.7, 0.0, 1.0)
    rib = 0.86 + 0.14 * np.cos(xx * 2.0 * math.pi * 24.0)
    lens_col = np.empty((s, s, 3), dtype=np.float32)
    lens_col[:, :, 0] = (92.0 + 78.0 * radial) * rib
    lens_col[:, :, 1] = (146.0 + 62.0 * radial) * rib
    lens_col[:, :, 2] = (158.0 + 54.0 * radial) * rib
    rgb = np.where(in_lens[:, :, None], lens_col, rgb)
    h = np.where(in_lens, 0.50 + radial * 0.12 + rib * 0.02, h)
    # Soft exterior rim glow on bezel
    glow = np.exp(-np.maximum(0.0, r - 0.375) / 0.06) * (~in_lens)
    rgb += glow[:, :, None] * np.array([18.0, 34.0, 38.0], dtype=np.float32)
    shaded, _, _ = height_shade(rgb, h, bump_strength=15.0, ao_strength=0.32, edge_wear=0.14, spec_strength=0.16, max_rgb=214.0)
    save_tex("tel_hl2", shaded, max_rgb=214.0)


# ============================================================================
# 4. CITADEL STATION SIGNAGE, BILLBOARDS & CONSOLES (15 Textures)
# ============================================================================

def _apply_sign_scanlines(rgb: np.ndarray, strength: float = 0.13, step: int = 4) -> np.ndarray:
    h = rgb.shape[0]
    yy = np.arange(h, dtype=np.float32)
    scan = 1.0 - strength * ((yy % step) < 1.0).astype(np.float32)
    return rgb * scan[:, None, None]


def _draw_octagonal_bay_plaque(
    rgb: np.ndarray,
    box: tuple[int, int, int, int],
    bg_col: tuple[int, int, int],
    fg_col: tuple[int, int, int],
    symbol: str,
) -> None:
    """Draws a crisp backlit Citadel Station octagonal numbered bay plaque (1:1 `tel_hsn*` style)."""
    x0, y0, x1, y1 = box
    w, h = x1 - x0, y1 - y0
    im = Image.new("RGB", (w, h), bg_col)
    dr = ImageDraw.Draw(im)
    # Soft radial backlight warmth
    yy, xx = np.mgrid[0:h, 0:w].astype(np.float32)
    nx = (xx / max(1, w - 1)) * 2.0 - 1.0
    ny = (yy / max(1, h - 1)) * 2.0 - 1.0
    vig = np.clip(1.0 - 0.24 * (nx * nx + ny * ny), 0.68, 1.06)
    bg_arr = np.asarray(im, dtype=np.float32) * vig[:, :, None]
    im = Image.fromarray(np.clip(bg_arr, 0, 218).astype(np.uint8), mode="RGB")
    dr = ImageDraw.Draw(im)

    # Outer octagonal chamfered frame outline matching vanilla `tel_hsn1/2/4/6/7/8`
    m = max(6, int(w * 0.04))
    ch = int(w * 0.17)
    oct_pts = [
        (m + ch, m), (w - m - ch, m), (w - m, m + ch), (w - m, h - m - ch),
        (w - m - ch, h - m), (m + ch, h - m), (m, h - m - ch), (m, m + ch),
    ]
    border_col = tuple(min(218, int(c * 0.62 + fg_col[i] * 0.52)) for i, c in enumerate(bg_col))
    dr.polygon(oct_pts, outline=border_col, width=max(4, w // 48))

    # Crisp geometric Star Wars/Citadel station numeral strokes matching vanilla silhouettes 1:1
    t = max(10, int(w * 0.115))
    lx, rx = int(w * 0.23), int(w * 0.77)
    ty, my, by = int(h * 0.17), int(h * 0.50), int(h * 0.83)
    if symbol == "1":
        cx = int(w * 0.50)
        dr.rectangle([cx - t // 2, ty, cx + t // 2, by], fill=fg_col)
        dr.rectangle([lx + int(w * 0.08), ty, cx + t // 2, ty + t], fill=fg_col)
    elif symbol == "2":
        dr.rectangle([lx, ty, rx, ty + t], fill=fg_col)
        dr.rectangle([rx - t, ty, rx, my + t // 2], fill=fg_col)
        dr.rectangle([lx, my - t // 2, rx, my + t // 2], fill=fg_col)
        dr.rectangle([lx, my - t // 2, lx + t, by], fill=fg_col)
        dr.rectangle([lx, by - t, rx, by], fill=fg_col)
    elif symbol == "3":
        dr.rectangle([lx, ty, rx, ty + t], fill=fg_col)
        dr.rectangle([rx - t, ty, rx, by], fill=fg_col)
        dr.rectangle([lx + int(w * 0.08), my - t // 2, rx, my + t // 2], fill=fg_col)
        dr.rectangle([lx, by - t, rx, by], fill=fg_col)
    elif symbol == "4":
        dr.rectangle([lx, ty, lx + t, my + t // 2], fill=fg_col)
        dr.rectangle([lx, my - t // 2, rx, my + t // 2], fill=fg_col)
        dr.rectangle([rx - t, ty, rx, by], fill=fg_col)
    elif symbol == "5":
        dr.rectangle([lx, ty, rx, ty + t], fill=fg_col)
        dr.rectangle([lx, ty, lx + t, my + t // 2], fill=fg_col)
        dr.rectangle([lx, my - t // 2, rx, my + t // 2], fill=fg_col)
        dr.rectangle([rx - t, my - t // 2, rx, by], fill=fg_col)
        dr.rectangle([lx, by - t, rx, by], fill=fg_col)
    elif symbol == "6":
        dr.rectangle([lx, ty, rx, ty + t], fill=fg_col)
        dr.rectangle([lx, ty, lx + t, by], fill=fg_col)
        dr.rectangle([lx, my - t // 2, rx, my + t // 2], fill=fg_col)
        dr.rectangle([rx - t, my - t // 2, rx, by], fill=fg_col)
        dr.rectangle([lx, by - t, rx, by], fill=fg_col)
    elif symbol == "chevron":
        # Vanilla angled L-chevron arrow (`tel_hsn1` bottom-right & `tel_hsn6`)
        dr.line([(int(w * 0.22), int(h * 0.52)), (int(w * 0.56), int(h * 0.80))], fill=fg_col, width=t)
        dr.line([(int(w * 0.56), int(h * 0.80)), (int(w * 0.78), int(h * 0.22))], fill=fg_col, width=t)
        dr.ellipse([int(w * 0.56) - t // 2, int(h * 0.80) - t // 2, int(w * 0.56) + t // 2, int(h * 0.80) + t // 2], fill=fg_col)

    arr = np.asarray(im, dtype=np.float32)
    arr = _apply_sign_scanlines(arr, strength=0.11, step=5)
    rgb[y0:y1, x0:x1] = np.clip(arr, 0.0, 218.0)


def build_tel_hsn1() -> None:
    s = 1024
    rgb = np.zeros((s, s, 3), dtype=np.float32)
    bg, fg = (182, 108, 22), (218, 178, 106)
    _draw_octagonal_bay_plaque(rgb, (0, 0, 512, 512), bg, fg, "1")
    _draw_octagonal_bay_plaque(rgb, (512, 0, 1024, 512), bg, fg, "2")
    _draw_octagonal_bay_plaque(rgb, (0, 512, 512, 1024), bg, fg, "3")
    _draw_octagonal_bay_plaque(rgb, (512, 512, 1024, 1024), bg, fg, "chevron")
    save_tex("tel_hsn1", rgb, max_rgb=218.0)


def build_tel_hsn2() -> None:
    s = 1024
    rgb = np.zeros((s, s, 3), dtype=np.float32)
    bg, fg = (182, 108, 22), (218, 178, 106)
    _draw_octagonal_bay_plaque(rgb, (0, 0, 512, 512), bg, fg, "1")
    _draw_octagonal_bay_plaque(rgb, (512, 0, 1024, 512), bg, fg, "2")
    _draw_octagonal_bay_plaque(rgb, (0, 512, 512, 1024), bg, fg, "3")
    _draw_octagonal_bay_plaque(rgb, (512, 512, 1024, 1024), bg, fg, "4")
    save_tex("tel_hsn2", rgb, max_rgb=218.0)


def build_tel_hsn4() -> None:
    s = 1024
    rgb = np.zeros((s, s, 3), dtype=np.float32)
    bg, fg = (178, 46, 24), (218, 134, 98)
    _draw_octagonal_bay_plaque(rgb, (0, 0, 512, 512), bg, fg, "1")
    _draw_octagonal_bay_plaque(rgb, (512, 0, 1024, 512), bg, fg, "2")
    _draw_octagonal_bay_plaque(rgb, (0, 512, 512, 1024), bg, fg, "3")
    _draw_octagonal_bay_plaque(rgb, (512, 512, 1024, 1024), bg, fg, "4")
    save_tex("tel_hsn4", rgb, max_rgb=218.0)


def build_tel_hsn6() -> None:
    s = 512
    rgb = np.zeros((s, s, 3), dtype=np.float32)
    _draw_octagonal_bay_plaque(rgb, (0, 0, s, s), (178, 46, 24), (218, 134, 98), "chevron")
    save_tex("tel_hsn6", rgb, max_rgb=218.0)


def build_tel_hsn7() -> None:
    s = 512
    rgb = np.zeros((s, s, 3), dtype=np.float32)
    _draw_octagonal_bay_plaque(rgb, (0, 0, s, s), (182, 108, 22), (218, 178, 106), "6")
    save_tex("tel_hsn7", rgb, max_rgb=218.0)


def build_tel_hsn8() -> None:
    s = 512
    rgb = np.zeros((s, s, 3), dtype=np.float32)
    _draw_octagonal_bay_plaque(rgb, (0, 0, s, s), (178, 46, 24), (218, 134, 98), "6")
    save_tex("tel_hsn8", rgb, max_rgb=218.0)


def build_tel_hsn3() -> None:
    """4 horizontal backlit Citadel Station district direction signs w/ crisp canon Aurebesh."""
    s = 1024
    rgb = np.full((s, s, 3), 18.0, dtype=np.float32)
    bars = [
        (12, 244, (24, 94, 194), (168, 208, 220), "DOCKING BAY"),
        (268, 500, (176, 78, 148), (218, 186, 212), "RESIDENTIAL"),
        (524, 756, (30, 152, 52), (184, 218, 186), "ITHORIAN ZONE"),
        (780, 1012, (186, 56, 34), (218, 178, 148), "CZERKA CORP"),
    ]
    for y0, y1, bg, fg, label in bars:
        im = Image.new("RGB", (s, y1 - y0), bg)
        dr = ImageDraw.Draw(im)
        dr.rectangle([8, 8, s - 9, y1 - y0 - 9], outline=fg, width=5)
        rgb[y0:y1, :] = np.asarray(im, dtype=np.float32)
        stamp_aurebesh(rgb, label, (36, y0 + 28, s - 36, y1 - 28), fg, glow=0.25, stroke=0.095)
    rgb = _apply_sign_scanlines(rgb, strength=0.12, step=4)
    save_tex("tel_hsn3", rgb, max_rgb=216.0)


def build_tel_hsn5() -> None:
    """Top emerald & cyan horizontal Aurebesh signs + bottom amber & crimson octagonal '5' bay plaques."""
    s = 1024
    rgb = np.full((s, s, 3), 18.0, dtype=np.float32)
    # Top emerald sign (y=0..250)
    rgb[4:246, :] = np.array([34, 162, 56], dtype=np.float32)
    stamp_aurebesh(rgb, "ITHORIAN", (32, 26, s - 32, 224), (192, 220, 194), glow=0.24, stroke=0.095)
    # Mid cyan sign (y=254..504)
    rgb[256:504, :] = np.array([28, 152, 194], dtype=np.float32)
    stamp_aurebesh(rgb, "TSF SECURITY", (32, 280, s - 32, 480), (192, 218, 222), glow=0.24, stroke=0.095)
    rgb[:508, :] = _apply_sign_scanlines(rgb[:508, :], strength=0.13, step=4)
    # Bottom twin octagonal '5' plaques
    _draw_octagonal_bay_plaque(rgb, (0, 512, 512, 1024), (182, 108, 22), (218, 178, 106), "5")
    _draw_octagonal_bay_plaque(rgb, (512, 512, 1024, 1024), (178, 46, 24), (218, 134, 98), "5")
    save_tex("tel_hsn5", rgb, max_rgb=218.0)


def build_tel_bbrds() -> None:
    """5-panel Citadel Station backlit Aurebesh billboard atlas (pixel-exact 1:1 vanilla UV slot alignment, bloom-safe)."""
    s = 1024
    rgb = np.full((s, s, 3), 20.0, dtype=np.float32)

    # 1. Left cyan vertical strip (`x=0..154`) — rotated 90° CCW so when mounted horizontally on
    # Citadel Station promenade billboards (which rotate 90° CW), the Aurebesh reads upright left-to-right!
    l_strip = np.full((154, s, 3), np.array([28, 152, 184], dtype=np.float32), dtype=np.float32)
    l_im = Image.fromarray(l_strip.astype(np.uint8))
    l_dr = ImageDraw.Draw(l_im)
    l_dr.rectangle([12, 10, s - 13, 144], outline=(176, 214, 222), width=5)
    l_strip = np.asarray(l_im, dtype=np.float32)
    stamp_aurebesh(l_strip, "CITADEL PROMENADE", (36, 26, s - 36, 128), (196, 220, 224), glow=0.22, stroke=0.095)
    rgb[:, 0:154] = np.rot90(l_strip, 1)

    # 2. Top-center cyan-framed banner (`x=156..860, y=0..236` -> exact vanilla `y=0.000..0.230`)
    rgb[0:236, 156:860] = np.array([24, 144, 178], dtype=np.float32)
    im_f = Image.fromarray(np.clip(rgb, 0, 218).astype(np.uint8))
    dr = ImageDraw.Draw(im_f)
    dr.rectangle([170, 12, 846, 224], outline=(182, 214, 220), width=6)
    rgb = np.asarray(im_f, dtype=np.float32)
    stamp_aurebesh(rgb, "CITADEL", (200, 26, 816, 118), (204, 220, 224), glow=0.22, stroke=0.09)
    stamp_aurebesh(rgb, "STATION", (200, 126, 816, 214), (204, 220, 224), glow=0.22, stroke=0.09)

    # 3. Mid-center crimson-amber Republic emblem banner (`x=156..860, y=240..548` -> exact vanilla `y=0.234..0.535`)
    rgb[240:548, 156:860] = np.array([194, 112, 22], dtype=np.float32)  # crisp amber outer frame
    rgb[248:540, 164:852] = np.array([186, 52, 24], dtype=np.float32)
    im_f = Image.fromarray(np.clip(rgb, 0, 218).astype(np.uint8))
    dr = ImageDraw.Draw(im_f)
    # Crisp amber oval Republic crest on left of red banner
    dr.ellipse([184, 272, 434, 514], fill=(208, 144, 28), outline=(218, 194, 128), width=5)
    dr.ellipse([218, 304, 400, 482], fill=(186, 52, 24))
    dr.polygon([(242, 393), (309, 326), (376, 393), (309, 460)], fill=(214, 168, 48))
    dr.ellipse([282, 366, 336, 420], fill=(186, 52, 24))
    rgb = np.asarray(im_f, dtype=np.float32)
    stamp_aurebesh(rgb, "TSF SECURITY", (454, 282, 836, 382), (218, 194, 126), glow=0.22, stroke=0.09)
    stamp_aurebesh(rgb, "RESTORATION", (454, 402, 836, 502), (218, 194, 126), glow=0.22, stroke=0.09)

    # 4. Bottom-center plum-magenta/cyan-framed banner (`x=156..860, y=552..1024` -> exact vanilla `y=0.539..1.000`)
    rgb[552:1024, 156:860] = np.array([164, 62, 126], dtype=np.float32)
    im_f = Image.fromarray(np.clip(rgb, 0, 218).astype(np.uint8))
    dr = ImageDraw.Draw(im_f)
    dr.rectangle([168, 566, 848, 1012], outline=(62, 194, 212), width=6)
    dr.line([(168, 728), (848, 728)], fill=(62, 194, 212), width=5)
    dr.line([(168, 874), (848, 874)], fill=(62, 194, 212), width=5)
    rgb = np.asarray(im_f, dtype=np.float32)
    stamp_aurebesh(rgb, "CANTINA", (196, 586, 820, 710), (110, 212, 220), glow=0.24, stroke=0.092)
    stamp_aurebesh(rgb, "ENTERTAINMENT", (192, 748, 824, 856), (110, 212, 220), glow=0.22, stroke=0.085)
    stamp_aurebesh(rgb, "TELOS PROMENADE", (192, 892, 824, 994), (110, 212, 220), glow=0.22, stroke=0.085)

    # 5. Right warm burnt-orange strip (`x=864..1024`) — rotated 90° CCW so crimson-gold seal sits
    # at bottom (left when mounted horizontally) and "TELOS DOCKING BAY" reads upright left-to-right!
    r_strip = np.full((160, s, 3), np.array([194, 110, 24], dtype=np.float32), dtype=np.float32)
    r_im = Image.fromarray(r_strip.astype(np.uint8))
    r_dr = ImageDraw.Draw(r_im)
    r_dr.rectangle([8, 8, s - 9, 152], outline=(218, 186, 112), width=4)
    r_dr.ellipse([22, 18, 146, 142], fill=(182, 46, 22), outline=(218, 186, 112), width=5)
    r_strip = np.asarray(r_im, dtype=np.float32)
    stamp_aurebesh(r_strip, "TELOS DOCK BAY", (174, 28, s - 28, 132), (218, 200, 146), glow=0.20, stroke=0.095)
    rgb[:, 864:1024] = np.rot90(r_strip, 1)

    rgb = _apply_sign_scanlines(rgb, strength=0.12, step=4)
    save_tex("tel_bbrds", rgb, max_rgb=216.0)


def build_tel_bbrds3() -> None:
    """Emerald/gold vertical Aurebesh banners + top-right Republic blue emblem + bottom-right gold starburst emblem."""
    s = 1024
    rgb = np.full((s, s, 3), 18.0, dtype=np.float32)
    # Left emerald vertical column (x=0..256)
    rgb[8:1016, 8:250] = np.array([28, 154, 48], dtype=np.float32)
    im = Image.fromarray(np.clip(rgb, 0, 218).astype(np.uint8))
    dr = ImageDraw.Draw(im)
    dr.rectangle([22, 22, 236, 1002], outline=(188, 220, 190), width=5)
    rgb = np.asarray(im, dtype=np.float32)
    stamp_aurebesh(rgb, "ITHORIAN", (38, 42, 220, 982), (196, 220, 198), glow=0.22, stroke=0.095, vertical=True)
    # Mid-left gold-amber vertical column (x=258..512)
    rgb[8:1016, 260:506] = np.array([178, 166, 26], dtype=np.float32)
    im = Image.fromarray(np.clip(rgb, 0, 218).astype(np.uint8))
    dr = ImageDraw.Draw(im)
    dr.rectangle([274, 22, 492, 1002], outline=(218, 214, 146), width=5)
    rgb = np.asarray(im, dtype=np.float32)
    stamp_aurebesh(rgb, "CITADEL", (290, 42, 476, 982), (218, 216, 164), glow=0.20, stroke=0.095, vertical=True)
    # Top-right Republic/Citadel cobalt crest (x=514..1020, y=4..510)
    rgb[4:510, 514:1020] = np.array([22, 82, 178], dtype=np.float32)
    # Bottom-right Telos amber starburst emblem (x=514..1020, y=514..1020)
    rgb[514:1020, 514:1020] = np.array([184, 128, 18], dtype=np.float32)
    im = Image.fromarray(np.clip(rgb, 0, 218).astype(np.uint8))
    dr = ImageDraw.Draw(im)
    # Republic circular segmented crest
    cx, cy = 767, 257
    dr.ellipse([cx - 196, cy - 196, cx + 196, cy + 196], fill=(42, 176, 214))
    dr.ellipse([cx - 144, cy - 144, cx + 144, cy + 144], fill=(22, 82, 178))
    dr.ellipse([cx - 64, cy - 64, cx + 64, cy + 64], fill=(42, 176, 214))
    dr.ellipse([cx - 32, cy - 32, cx + 32, cy + 32], fill=(22, 82, 178))
    for ang in (0, 90, 180, 270):
        rad = math.radians(ang)
        dr.line([(cx + int(math.cos(rad) * 56), cy + int(math.sin(rad) * 56)),
                 (cx + int(math.cos(rad) * 196), cy + int(math.sin(rad) * 196))], fill=(42, 176, 214), width=26)
    # Telos Restoration horned flame/leaf crest
    cx2, cy2 = 767, 767
    crest = [
        (cx2, cy2 - 178), (cx2 + 54, cy2 - 96), (cx2 + 128, cy2 - 134),
        (cx2 + 168, cy2 + 12), (cx2 + 114, cy2 + 144), (cx2, cy2 + 106),
        (cx2 - 114, cy2 + 144), (cx2 - 168, cy2 + 12), (cx2 - 128, cy2 - 134),
        (cx2 - 54, cy2 - 96),
    ]
    dr.polygon(crest, fill=(218, 198, 42))
    dr.ellipse([cx2 - 74, cy2 - 64, cx2 + 74, cy2 + 84], fill=(184, 128, 18))
    dr.ellipse([cx2 - 30, cy2 + 96, cx2 + 30, cy2 + 156], fill=(218, 198, 42))
    rgb = _apply_sign_scanlines(np.asarray(im, dtype=np.float32), strength=0.11, step=4)
    save_tex("tel_bbrds3", rgb, max_rgb=216.0)


def build_tel_bbrds4() -> None:
    """4 vertical framed backlit Aurebesh sign columns (`202tel` entertainment promenade)."""
    s = 1024
    rgb = np.full((s, s, 3), 16.0, dtype=np.float32)
    cols = [
        (12, 246, (28, 46, 152), (168, 196, 222), "CANTINA"),
        (266, 500, (148, 34, 24), (218, 194, 152), "PAZAAK"),
        (522, 756, (108, 42, 134), (212, 182, 218), "ENTERTAIN"),
        (778, 1012, (74, 118, 28), (208, 218, 146), "CZERKA"),
    ]
    for x0, x1, bg, fg, label in cols:
        rgb[10:1014, x0:x1] = np.array(bg, dtype=np.float32)
        im = Image.fromarray(np.clip(rgb, 0, 218).astype(np.uint8))
        dr = ImageDraw.Draw(im)
        dr.rectangle([x0 + 8, 18, x1 - 8, 1006], outline=fg, width=5)
        dr.rectangle([x0 + 18, 28, x1 - 18, 996], outline=tuple(int(c * 0.65) for c in fg), width=2)
        rgb = np.asarray(im, dtype=np.float32)
        stamp_aurebesh(rgb, label, (x0 + 30, 56, x1 - 30, 968), fg, glow=0.26, stroke=0.092, vertical=True)
    rgb = _apply_sign_scanlines(rgb, strength=0.12, step=4)
    save_tex("tel_bbrds4", rgb, max_rgb=216.0)


def build_tel_hcmp() -> None:
    """Heavy 4-tier brushed Republic alloy Citadel control-room computer housing bank (14,376 faces!)."""
    s = 1024
    rgb, h = make_metal_canvas(s, (112, 107, 98), seed=310, vertical_brush=True, grain_amp=7.5, mottle_amp=10.0, warm_grime=0.12)
    # 4 horizontal equipment rack tiers (`0..0.24`, `0.24..0.52`, `0.52..0.78`, `0.78..1.00`)
    for yf in (0.01, 0.24, 0.52, 0.78, 0.99):
        carve_hline(h, yf, width_px=7, depth=0.22)
    # Tier 1: upper riveted service covers w/ horizontal vent slots
    for xf in (0.14, 0.42, 0.68, 0.92):
        carve_vline(h, xf, width_px=4, depth=0.14, y0_f=0.01, y1_f=0.24)
    for bx in (0.08, 0.30, 0.56, 0.80):
        carve_rect_bevel(h, bx, 0.06, bx + 0.08, 0.12, delta=-0.12, bevel_px=3)
        carve_bolt(h, rgb, bx - 0.02, 0.18, r_px=4.0, recessed=True)
    # Tier 2: diagnostic relay modules & access latches
    for i in range(6):
        x0 = 0.02 + i * 0.162
        carve_rect_bevel(h, x0, 0.27, x0 + 0.148, 0.49, delta=0.05, bevel_px=5)
        carve_rect_bevel(h, x0 + 0.025, 0.31, x0 + 0.075, 0.44, delta=-0.12, bevel_px=3)
        carve_bolt(h, rgb, x0 + 0.115, 0.34, r_px=4.5, recessed=True)
        carve_bolt(h, rgb, x0 + 0.115, 0.43, r_px=4.5, recessed=True)
    # Tier 3: dark slotted cooling channel bank
    m_t3 = carve_rect_bevel(h, 0.0, 0.54, 1.0, 0.76, delta=-0.08, bevel_px=5)
    rgb -= m_t3[:, :, None] * 14.0
    for i in range(10):
        sx = 0.03 + i * 0.097
        mv = carve_pill(h, sx, 0.59, sx + 0.032, 0.71, delta=-0.20, bevel_px=4)
        rgb -= mv[:, :, None] * 48.0
    # Tier 4: 18 heavy vertical intake louver slots along bottom
    for i in range(18):
        sx = 0.018 + i * 0.0545
        mv = carve_pill(h, sx, 0.815, sx + 0.028, 0.965, delta=-0.26, bevel_px=4)
        rgb -= mv[:, :, None] * 78.0
    shaded, _, _ = height_shade(rgb, h, bump_strength=18.0, ao_strength=0.45, edge_wear=0.14, spec_strength=0.15)
    save_tex("tel_hcmp", shaded)


def build_tel_mon1() -> None:
    """Citadel Station Architectural Blueprint CRT Monitor (`y=0.25..0.75` exact 1:1 UV frame match!)."""
    s = 1024
    # Vanilla `tel_mon1` has bright padding outside y=0.24..0.76 (meshes UV-map strictly inside the bezel!)
    rgb = np.full((s, s, 3), 210.0, dtype=np.float32)
    # Dark brushed alloy monitor housing bezel (y=244..780)
    rgb[244:780, :] = np.array([24, 30, 38], dtype=np.float32)
    im = Image.fromarray(rgb.astype(np.uint8))
    dr = ImageDraw.Draw(im)
    # Top status LED strip (y=252..282)
    dr.rectangle([8, 250, s - 9, 284], fill=(16, 20, 28), outline=(62, 74, 88), width=2)
    for i in range(18):
        lx = 24 + i * 54
        col = (196, 56, 38) if i in (2, 13, 14) else ((48, 178, 212) if i % 2 == 0 else (204, 152, 42))
        dr.rectangle([lx, 259, lx + 28, 275], fill=col)
    # Main CRT blueprint viewport (x=14..1010, y=292..718)
    vx0, vy0, vx1, vy1 = 14, 292, 1010, 718
    vw, vh = vx1 - vx0, vy1 - vy0
    yy, xx = np.mgrid[0:vh, 0:vw].astype(np.float32)
    nx, ny = (xx / vw) * 2.0 - 1.0, (yy / vh) * 2.0 - 1.0
    vig = np.exp(-0.55 * (nx * nx * 0.5 + ny * ny * 0.7))
    crt = np.empty((vh, vw, 3), dtype=np.float32)
    crt[:, :, 0] = 10.0 + 14.0 * vig
    crt[:, :, 1] = 66.0 + 54.0 * vig
    crt[:, :, 2] = 128.0 + 68.0 * vig
    # Engineering grid
    grid = ((np.arange(vw)[None, :] % 32 == 0) | (np.arange(vh)[:, None] % 32 == 0)).astype(np.float32) * 0.25
    crt += grid[:, :, None] * np.array([28.0, 96.0, 128.0], dtype=np.float32)
    im.paste(Image.fromarray(np.clip(crt, 0, 216).astype(np.uint8)), (vx0, vy0))
    dr = ImageDraw.Draw(im)
    # Crisp Citadel Station module blueprint schematics matching vanilla layout 1:1
    line_hi = (118, 214, 224)
    line_mid = (52, 174, 212)
    # Left bright docking bay schematic block
    dr.rectangle([38, 336, 434, 672], fill=(28, 134, 206), outline=line_hi, width=3)
    dr.rectangle([62, 362, 410, 646], outline=line_hi, width=2)
    for gx in range(96, 400, 48):
        dr.line([(gx, 362), (gx, 646)], fill=(68, 184, 218), width=1)
    # Center corridor & holding-cell floorplan wireframe
    dr.rectangle([454, 336, 738, 672], outline=line_hi, width=3)
    dr.rectangle([498, 386, 694, 598], outline=line_mid, width=2)
    dr.rectangle([540, 428, 652, 556], fill=(20, 96, 166), outline=line_hi, width=2)
    dr.line([(454, 492), (540, 492)], fill=line_hi, width=2)
    dr.line([(652, 492), (738, 492)], fill=line_hi, width=2)
    # Right docking ring & telemetry readouts
    dr.rectangle([756, 336, 988, 520], outline=line_hi, width=2)
    dr.rectangle([756, 540, 988, 672], fill=(28, 136, 204), outline=line_hi, width=3)
    dr.ellipse([812, 364, 932, 484], outline=line_hi, width=3)
    dr.ellipse([846, 398, 898, 450], outline=line_mid, width=2)
    # Bottom control dial/button strip (y=726..772)
    dr.rectangle([8, 726, s - 9, 772], fill=(16, 22, 30), outline=(66, 80, 96), width=2)
    for i in range(14):
        cx = 44 + i * 70
        dr.ellipse([cx - 14, 735, cx + 14, 763], fill=(28, 42, 56), outline=(88, 184, 214), width=2)
    out = np.asarray(im, dtype=np.float32)
    stamp_aurebesh(out, "CITADEL DECK", (48, 298, 520, 330), (156, 218, 224), glow=0.20, stroke=0.085)
    stamp_aurebesh(out, "SECTOR MAP", (762, 298, 984, 330), (156, 218, 224), glow=0.20, stroke=0.085)
    out[292:718, 14:1010] = _apply_sign_scanlines(out[292:718, 14:1010], strength=0.14, step=4)
    save_tex("tel_mon1", out, max_rgb=216.0)


def build_tel_mon2() -> None:
    """Citadel Station Telemetry Aurebesh Data Stream & Cyan Spectrum Graph CRT (81 meshes!)."""
    s = 1024
    yy, xx = np.mgrid[0:s, 0:s].astype(np.float32) / s
    # Deep cobalt CRT background
    rgb = np.empty((s, s, 3), dtype=np.float32)
    rgb[:, :, 0] = 10.0 + 12.0 * (1.0 - np.abs(xx - 0.5))
    rgb[:, :, 1] = 88.0 + 36.0 * (1.0 - np.abs(yy - 0.5))
    rgb[:, :, 2] = 172.0 + 36.0 * (1.0 - np.abs(xx - 0.5))
    # Brighter left Aurebesh telemetry column & center scrolling frequency spectrum bar (1:1 vanilla layout)
    in_left = (xx >= 0.02) & (xx <= 0.34)
    rgb[in_left] = np.array([28, 146, 214], dtype=np.float32)
    # Jagged spectrum waveform along right edge of left column (`x=0.34..0.54`)
    rng = np.random.default_rng(312)
    im = Image.fromarray(np.clip(rgb, 0, 216).astype(np.uint8))
    dr = ImageDraw.Draw(im)
    for row in range(0, s, 12):
        amp = int(34 + 130 * (0.5 + 0.5 * math.sin(row * 0.023) * math.cos(row * 0.061)) + rng.integers(0, 32))
        dr.rectangle([348, row, 348 + amp, row + 8], fill=(24, 152, 214))
    # Right cyan traffic-log column (`x=0.56..0.76`)
    dr.rectangle([576, 12, 774, s - 12], fill=(26, 142, 210), outline=(96, 206, 222), width=3)
    # Vertical oscilloscope trace line (`x=0.81`)
    pts = [(828 + int(18 * math.sin(y * 0.075) * math.cos(y * 0.019)), y) for y in range(0, s, 6)]
    dr.line(pts, fill=(92, 204, 222), width=3)
    rgb = np.asarray(im, dtype=np.float32)
    # Crisp Aurebesh rows in left & right columns
    rows_l = ["CITADEL", "DOCK BAY", "SHUTTLE", "ORBITAL", "SHIELD", "REACTOR", "RESTORE", "TSF NET", "SECTOR", "TRAFFIC", "LIFE SYS", "COMMLINK"]
    for i, txt in enumerate(rows_l):
        y0 = 18 + i * 82
        stamp_aurebesh(rgb, txt, (36, y0, 328, y0 + 52), (164, 218, 224), glow=0.18, stroke=0.085)
    for i, txt in enumerate(rows_l[::-1]):
        y0 = 24 + i * 82
        stamp_aurebesh(rgb, txt[:6], (592, y0, 758, y0 + 44), (154, 214, 222), glow=0.16, stroke=0.085)
    rgb = _apply_sign_scanlines(rgb, strength=0.14, step=4)
    save_tex("tel_mon2", rgb, max_rgb=216.0)


def build_tel_cp01() -> None:
    """Citadel Control Console Mixer: twin amber VU meters, rotary knobs, 6 vertical faders & 5x5 keypad (8x over 128px!)."""
    s = 1024
    rgb, h = make_metal_canvas(s, (92, 94, 84), seed=315, vertical_brush=False, grain_amp=6.5, mottle_amp=8.0)
    # Outer dark alloy bezel frame
    carve_rect_bevel(h, 0.0, 0.0, 1.0, 1.0, delta=0.0, bevel_px=2)
    carve_rect_bevel(h, 0.045, 0.045, 0.955, 0.955, delta=-0.08, bevel_px=8)
    # Left dark mixer deck recess (x=0.07..0.64, y=0.07..0.93)
    m_l = carve_rect_bevel(h, 0.07, 0.07, 0.645, 0.93, delta=-0.10, bevel_px=6)
    rgb = rgb * (1.0 - m_l[:, :, None] * 0.45) + np.array([34, 38, 36], dtype=np.float32) * (m_l[:, :, None] * 0.45)
    shaded, _, _ = height_shade(rgb, h, bump_strength=16.0, ao_strength=0.42, edge_wear=0.12, spec_strength=0.14)

    im = Image.fromarray(np.clip(shaded, 0, 218).astype(np.uint8))
    dr = ImageDraw.Draw(im)
    # Twin warm-amber backlit VU/oscilloscope meters top-left (`y=96..340`)
    for mx0 in (106, 376):
        mx1 = mx0 + 244
        dr.rectangle([mx0 - 8, 92, mx1 + 8, 340], fill=(22, 24, 24), outline=(104, 110, 98), width=4)
        dr.rectangle([mx0, 102, mx1, 276], fill=(168, 128, 32))
        # Crisp meter scale & twin audio bar waveforms
        for bar in range(6):
            bx = mx0 + 18 + bar * 36
            bh = 44 + ((bar * 37 + mx0) % 92)
            dr.rectangle([bx, 260 - bh, bx + 22, 264], fill=(214, 198, 92), outline=(88, 52, 16), width=2)
        dr.line([(mx0 + 6, 188), (mx1 - 6, 188)], fill=(48, 36, 16), width=3)
        # 2 rotary gain knobs below each meter
        for kx in (mx0 + 62, mx0 + 182):
            dr.ellipse([kx - 28, 286, kx + 28, 336], fill=(28, 30, 32), outline=(112, 118, 108), width=3)
            dr.line([(kx, 311), (kx + 16, 294)], fill=(214, 178, 72), width=4)
    # 6 tactile vertical fader sliders bottom-left (`y=520..920`)
    fader_pos = (0.28, 0.62, 0.44, 0.74, 0.36, 0.56)
    for i, fp in enumerate(fader_pos):
        fx = 114 + i * 92
        dr.rectangle([fx - 18, 512, fx + 18, 920], fill=(22, 24, 26), outline=(84, 88, 82), width=2)
        dr.rectangle([fx - 6, 532, fx + 6, 900], fill=(8, 10, 12))
        fy = int(552 + fp * 310)
        dr.rectangle([fx - 26, fy - 18, fx + 26, fy + 18], fill=(156, 160, 152), outline=(36, 38, 40), width=3)
        dr.line([(fx - 22, fy), (fx + 22, fy)], fill=(28, 30, 32), width=3)
    # Right side: 5x5 backlit push-button matrix & status LEDs (`x=688..946`)
    dr.rectangle([684, 92, 950, 924], fill=(24, 28, 30), outline=(92, 98, 90), width=3)
    for r in range(8):
        for c in range(4):
            bx = 702 + c * 60
            by = 116 + r * 96
            col = (204, 158, 46) if (r + c) % 5 == 0 else ((62, 178, 198) if (r * 3 + c) % 7 == 0 else (72, 78, 74))
            dr.rectangle([bx, by, bx + 44, by + 56], fill=col, outline=(18, 20, 22), width=3)
    out = _apply_sign_scanlines(np.asarray(im, dtype=np.float32), strength=0.06, step=6)
    save_tex("tel_cp01", out, max_rgb=216.0)


# ============================================================================
# 5. RESTORATION ZONE & MILITARY BASE (12 Textures — 1024x1024)
# ============================================================================

def _domain_warped_ridges(size: int, seed: int, fx_scale: float = 1.0, fy_scale: float = 1.0) -> tuple[np.ndarray, np.ndarray]:
    """Organic 100% seamless jagged rock ridges & fracture crevices via domain-warped periodic fBm (ZERO cobblestone polygons!)."""
    wx = (periodic_noise(size, seed + 1, 2.0, 14.0, 1.65) - 0.5) * 46.0
    wy = (periodic_noise(size, seed + 2, 2.0, 14.0, 1.65) - 0.5) * 46.0
    base_a = periodic_anisotropic_noise(size, seed + 3, fx_scale=fx_scale, fy_scale=fy_scale, beta=1.35, max_freq=64.0)
    base_b = periodic_anisotropic_noise(size, seed + 4, fx_scale=fx_scale * 2.1, fy_scale=fy_scale * 2.1, beta=1.20, max_freq=140.0)
    # Periodic integer+bilinear domain warp (100% seamless wrap!)
    yy, xx = np.mgrid[0:size, 0:size].astype(np.float32)
    sx = ((xx + wx) % size).astype(np.int32)
    sy = ((yy + wy) % size).astype(np.int32)
    wa = base_a[sy, sx]
    wb = base_b[sy, sx]
    # Sharp craggy rock ledges (billow + ridged creases) without closed spiderweb cells
    ridges = np.abs(wa) * 0.65 + np.abs(wb) * 0.35
    crevices = np.power(np.clip(1.0 - np.abs(wa * 1.35), 0.0, 1.0), 4.2) * 0.72 + np.power(np.clip(1.0 - np.abs(wb * 1.45), 0.0, 1.0), 4.8) * 0.42
    return ridges.astype(np.float32), np.clip(crevices, 0.0, 1.0).astype(np.float32)


def _build_basalt_rock(name: str, base_rgb: tuple[float, float, float], seed: int, moss_amt: float = 0.25, rust_amt: float = 0.28) -> None:
    """Seamless domain-warped stratified weathered Telos coastal basalt rock (craggy ledges, zero Voronoi cobbles)."""
    s = 1024
    ridges, cracks = _domain_warped_ridges(s, seed + 10, fx_scale=1.6, fy_scale=0.85)
    n_macro = periodic_noise(s, seed + 1, 2.0, 16.0, 1.70)
    n_mid = periodic_noise(s, seed + 2, 14.0, 76.0, 1.35)
    n_fine = periodic_noise(s, seed + 3, 56.0, 360.0, 0.90)
    strata = periodic_anisotropic_noise(s, seed + 4, fx_scale=3.6, fy_scale=0.65, beta=1.25)

    h = 0.50 + (ridges - 0.35) * 0.36 + (n_macro - 0.5) * 0.34 + (n_mid - 0.5) * 0.24 + (n_fine - 0.5) * 0.16 + strata * 0.09 - cracks * 0.22
    rgb = np.empty((s, s, 3), dtype=np.float32)
    for c in range(3):
        rgb[:, :, c] = (
            base_rgb[c]
            + (n_macro - 0.5) * 38.0
            + (n_mid - 0.5) * 30.0
            + (n_fine - 0.5) * 30.0
            + strata * 13.0
            + (ridges - 0.32) * 30.0
        )
    # Iron-oxide weathered rust mineral veins along strata & ledges
    rust_m = np.clip((periodic_noise(s, seed + 6, 4.0, 44.0, 1.40) - 0.48) * 2.6, 0.0, 1.0) * rust_amt
    rgb[:, :, 0] = rgb[:, :, 0] * (1.0 - rust_m) + 114.0 * rust_m
    rgb[:, :, 1] = rgb[:, :, 1] * (1.0 - rust_m) + 74.0 * rust_m
    rgb[:, :, 2] = rgb[:, :, 2] * (1.0 - rust_m) + 42.0 * rust_m
    # Coastal olive-lichen & moss crust in sheltered hollows
    moss_m = np.clip((periodic_noise(s, seed + 7, 5.0, 48.0, 1.40) - 0.50) * 2.8, 0.0, 1.0) * moss_amt
    rgb[:, :, 0] = rgb[:, :, 0] * (1.0 - moss_m) + 60.0 * moss_m
    rgb[:, :, 1] = rgb[:, :, 1] * (1.0 - moss_m) + 78.0 * moss_m
    rgb[:, :, 2] = rgb[:, :, 2] * (1.0 - moss_m) + 40.0 * moss_m
    # Deep natural fracture shadows
    rgb *= (1.0 - cracks * 0.42)[:, :, None]

    shaded, _, _ = height_shade(rgb, h.astype(np.float32), bump_strength=28.0, ao_strength=0.54, edge_wear=0.18, spec_strength=0.09)
    save_tex(name, shaded)


def build_tel_rock02() -> None:
    _build_basalt_rock("tel_rock02", (60, 62, 56), seed=402, moss_amt=0.30, rust_amt=0.38)


def build_tel_rock03() -> None:
    _build_basalt_rock("tel_rock03", (68, 70, 64), seed=403, moss_amt=0.32, rust_amt=0.26)


def build_tel_rock07() -> None:
    _build_basalt_rock("tel_rock07", (66, 68, 62), seed=407, moss_amt=0.26, rust_amt=0.28)


def _make_grass_field(size: int, seed: int) -> tuple[np.ndarray, np.ndarray]:
    """Seamless Restoration Zone highland meadow turf: organic mossy-loam/olive/ochre patches + 96,000+ crisp grass blades!"""
    rng = np.random.default_rng(seed + 77)
    macro = periodic_noise(size, seed + 1, 2.0, 14.0, 1.72)
    clump = periodic_noise(size, seed + 2, 12.0, 84.0, 1.28)
    grit = periodic_noise(size, seed + 3, 56.0, 360.0, 0.90) - 0.5

    # Multi-scale organic biome patches breaking up uniform khaki-green:
    # 1) Damp dark mossy-loam earth hollows (`loam_m`),
    # 2) Lush deep olive-emerald clover/moss clusters (`moss_m`),
    # 3) Sun-cured warm golden-ochre dry highland grass sweeps (`ochre_m`).
    loam_f = periodic_noise(size, seed + 11, 2.0, 16.0, 1.60)
    moss_f = periodic_noise(size, seed + 12, 3.0, 22.0, 1.55)
    ochre_f = periodic_noise(size, seed + 13, 2.0, 18.0, 1.62)
    loam_m = np.clip((0.35 - loam_f) * 3.4, 0.0, 1.0)
    moss_m = np.clip((moss_f - 0.56) * 2.8, 0.0, 1.0) * (1.0 - loam_m * 0.7)
    ochre_m = np.clip((ochre_f - 0.58) * 2.8, 0.0, 1.0) * (1.0 - loam_m * 0.6)

    # Rich damp earth & mossy turf understory
    rgb = np.empty((size, size, 3), dtype=np.float32)
    rgb[:, :, 0] = 52.0 + macro * 28.0 + clump * 16.0 + grit * 22.0
    rgb[:, :, 1] = 54.0 + macro * 30.0 + clump * 18.0 + grit * 22.0
    rgb[:, :, 2] = 28.0 + macro * 14.0 + clump * 10.0 + grit * 14.0
    # Blend dark damp mossy-loam soil, rich olive moss, and warm ochre straw into understory
    loam_col = np.array([44.0, 38.0, 22.0], dtype=np.float32)[None, None, :] + grit[:, :, None] * 16.0
    moss_col = np.array([42.0, 64.0, 28.0], dtype=np.float32)[None, None, :]
    ochre_col = np.array([98.0, 84.0, 40.0], dtype=np.float32)[None, None, :]
    rgb = rgb * (1.0 - loam_m[:, :, None] * 0.72) + loam_col * (loam_m[:, :, None] * 0.72)
    rgb = rgb * (1.0 - moss_m[:, :, None] * 0.55) + moss_col * (moss_m[:, :, None] * 0.55)
    rgb = rgb * (1.0 - ochre_m[:, :, None] * 0.45) + ochre_col * (ochre_m[:, :, None] * 0.45)
    h = 0.28 + macro * 0.14 + clump * 0.10 + grit * 0.08 - loam_m * 0.08

    # Per-pixel color tint multiplier field so grass blades naturally inherit lush-olive vs golden-ochre vs shady-loam patches!
    blade_tint = np.ones((size, size, 3), dtype=np.float32)
    blade_tint[:, :, 0] = 1.0 - moss_m * 0.24 + ochre_m * 0.22 - loam_m * 0.20
    blade_tint[:, :, 1] = 1.0 + moss_m * 0.12 + ochre_m * 0.06 - loam_m * 0.22
    blade_tint[:, :, 2] = 1.0 - moss_m * 0.10 - ochre_m * 0.16 - loam_m * 0.18

    # Layer 96,000+ crisp toroidally-wrapped individual curved grass blades (dark shadow -> mid olive -> sunlit sedge tips!)
    layers = [
        (36000, 12, 24, (40, 46, 22), (58, 64, 30), 0.10, 0.25),  # deep shadow understory blades
        (36000, 10, 22, (68, 78, 38), (96, 100, 50), 0.22, 0.55),  # main Telos olive-sage turf blades
        (24000, 8, 18, (108, 104, 54), (144, 128, 68), 0.34, 0.72),  # sunlit dry sedge & ochre clover tips
    ]
    for count, lmin, lmax, c_lo, c_hi, h_add, loam_thin in layers:
        x0 = rng.uniform(0.0, size, size=count).astype(np.float32)
        y0 = rng.uniform(0.0, size, size=count).astype(np.float32)
        # Thin upper grass blades naturally inside damp dark mossy-loam soil pockets
        keep_prob = 1.0 - loam_m[y0.astype(np.int32) % size, x0.astype(np.int32) % size] * loam_thin
        keep = rng.random(count) < keep_prob
        x0 = x0[keep]
        y0 = y0[keep]
        n_k = len(x0)
        ang = rng.uniform(0.0, 2.0 * math.pi, size=n_k).astype(np.float32)
        length = rng.uniform(float(lmin), float(lmax), size=n_k).astype(np.float32)
        bend = rng.uniform(-0.45, 0.45, size=n_k).astype(np.float32)
        tint = rng.uniform(0.0, 1.0, size=n_k).astype(np.float32)
        dx = np.cos(ang) * length
        dy = np.sin(ang) * length
        px = -dy * bend
        py = dx * bend
        c0 = np.array(c_lo, dtype=np.float32)
        c1 = np.array(c_hi, dtype=np.float32)
        cols = c0[None, :] * (1.0 - tint[:, None]) + c1[None, :] * tint[:, None]
        # Modulate blade base color by local biome patch (olive moss / golden ochre / dark loam)
        cols *= blade_tint[y0.astype(np.int32) % size, x0.astype(np.int32) % size]
        # Rasterize 7 sample steps along each curved blade (100% vectorized, toroidal wrap!)
        for k in range(7):
            t = k / 6.0
            bx = (x0 + dx * t + px * (t * t)).astype(np.int32) % size
            by = (y0 + dy * t + py * (t * t)).astype(np.int32) % size
            shade_t = 0.66 + 0.48 * t
            rgb[by, bx] = cols * shade_t
            h[by, bx] = np.maximum(h[by, bx], 0.32 + h_add * (0.45 + 0.55 * t))
            if k < 4:
                bx2 = (bx + 1) % size
                rgb[by, bx2] = cols * (shade_t * 0.90)
                h[by, bx2] = np.maximum(h[by, bx2], 0.30 + h_add * (0.35 + 0.45 * t))

    return np.clip(rgb, 0.0, 214.0).astype(np.float32), h.astype(np.float32)


def build_tel_grass() -> None:
    s = 1024
    rgb, h = _make_grass_field(s, seed=410)
    shaded, _, _ = height_shade(rgb, h, bump_strength=16.0, ao_strength=0.40, edge_wear=0.06, spec_strength=0.04)
    save_tex("tel_grass", shaded)


def build_tel_rock() -> None:
    """Vertical Telos coastal basalt cliff w/ jagged vertical rock strata & crisp overhanging grass blades at top/bottom (1:1 UV!)."""
    s = 1024
    # Vertically striated domain-warped craggy coastal cliff faces (ZERO cobblestone polygon outlines!)
    ridges_v, cracks_v = _domain_warped_ridges(s, 411, fx_scale=0.55, fy_scale=3.8)
    ridges_h, cracks_h = _domain_warped_ridges(s, 412, fx_scale=2.4, fy_scale=0.85)
    n_macro = periodic_noise(s, 413, 2.0, 16.0, 1.70)
    v_strata = periodic_anisotropic_noise(s, 414, fx_scale=0.45, fy_scale=7.5, beta=1.20, max_freq=180.0)
    n_fine = periodic_noise(s, 415, 48.0, 360.0, 0.90) - 0.5

    cracks = np.clip(cracks_v * 0.72 + cracks_h * 0.38, 0.0, 1.0)
    rock_h = (
        0.48
        + (ridges_v - 0.32) * 0.34
        + (ridges_h - 0.32) * 0.16
        + (n_macro - 0.5) * 0.28
        + v_strata * 0.18
        + n_fine * 0.15
        - cracks * 0.24
    )
    rock_rgb = np.empty((s, s, 3), dtype=np.float32)
    for c, base in enumerate((56.0, 58.0, 54.0)):
        rock_rgb[:, :, c] = (
            base
            + (n_macro - 0.5) * 32.0
            + v_strata * 22.0
            + (ridges_v - 0.32) * 26.0
            + n_fine * 28.0
        )
    # Subtle coastal rust & damp olive-moss streaking down vertical rock ribs
    rust_s = np.clip((periodic_noise(s, 419, 4.0, 40.0, 1.45) - 0.52) * 2.4, 0.0, 1.0) * 0.24
    rock_rgb[:, :, 0] = rock_rgb[:, :, 0] * (1.0 - rust_s) + 96.0 * rust_s
    rock_rgb[:, :, 1] = rock_rgb[:, :, 1] * (1.0 - rust_s) + 68.0 * rust_s
    rock_rgb[:, :, 2] = rock_rgb[:, :, 2] * (1.0 - rust_s) + 42.0 * rust_s
    moss_s = np.clip((periodic_noise(s, 429, 5.0, 44.0, 1.45) - 0.50) * 2.4, 0.0, 1.0) * 0.26
    rock_rgb[:, :, 0] = rock_rgb[:, :, 0] * (1.0 - moss_s) + 60.0 * moss_s
    rock_rgb[:, :, 1] = rock_rgb[:, :, 1] * (1.0 - moss_s) + 74.0 * moss_s
    rock_rgb[:, :, 2] = rock_rgb[:, :, 2] * (1.0 - moss_s) + 38.0 * moss_s
    rock_rgb *= (1.0 - cracks * 0.44)[:, :, None]

    # Overhanging coastal grass lip along top (`y=0..0.15`) & mossy grass transition at bottom (`y=0.86..1.0`)
    grass_rgb, grass_h = _make_grass_field(s, seed=416)
    yy = np.arange(s, dtype=np.float32)[:, None] / s
    tuft_n = periodic_anisotropic_noise(s, 417, fx_scale=0.35, fy_scale=16.0, beta=1.05, max_freq=260.0)
    edge_n = (periodic_noise(s, 418, 3.0, 28.0, 1.45) - 0.5) * 0.065 + tuft_n * 0.036
    top_lip = np.clip(((0.125 + edge_n) - yy) / 0.022, 0.0, 1.0)
    bot_lip = np.clip((yy - (0.875 + edge_n * 0.8)) / 0.032, 0.0, 1.0)
    g_mask = np.clip(top_lip + bot_lip, 0.0, 1.0)
    # Deep shadow right beneath overhanging grass lip
    overhang_sh = np.exp(-np.maximum(0.0, yy - (0.125 + edge_n)) / 0.055) * (1.0 - top_lip)
    rock_rgb *= (1.0 - overhang_sh * 0.52)[:, :, None]

    rgb = rock_rgb * (1.0 - g_mask[:, :, None]) + grass_rgb * g_mask[:, :, None]
    h = rock_h * (1.0 - g_mask) + (grass_h + 0.14 * top_lip) * g_mask
    # Draw 4,500 crisp overhanging grass blades dangling below the top cliff lip!
    rng = np.random.default_rng(4191)
    bx0 = rng.integers(0, s, size=4500)
    edge_row = ((0.115 + edge_n[128, bx0]) * s).astype(np.int32)
    blen = rng.integers(14, 46, size=4500)
    lean = rng.uniform(-0.28, 0.28, size=4500).astype(np.float32)
    bcol = np.stack([rng.uniform(58, 96, 4500), rng.uniform(66, 102, 4500), rng.uniform(32, 54, 4500)], axis=1).astype(np.float32)
    for k in range(10):
        t = k / 9.0
        px = (bx0 + (lean * blen * t)).astype(np.int32) % s
        py = np.clip(edge_row + (blen * t).astype(np.int32), 0, s - 1)
        rgb[py, px] = bcol * (1.05 - 0.35 * t)
        h[py, px] = np.maximum(h[py, px], 0.58 - 0.10 * t)

    shaded, _, _ = height_shade(rgb, h.astype(np.float32), bump_strength=28.0, ao_strength=0.52, edge_wear=0.14, spec_strength=0.07)
    save_tex("tel_rock", shaded)


def build_tel_trunk01() -> None:
    """Rugged deeply fissured vertical Restoration Zone coastal tree bark w/ mossy root collar."""
    s = 1024
    ridges_b, cracks_b = _domain_warped_ridges(s, 420, fx_scale=0.35, fy_scale=7.5)
    bark_v = periodic_anisotropic_noise(s, 421, fx_scale=0.38, fy_scale=9.5, beta=1.20, max_freq=260.0)
    bark_fine = periodic_anisotropic_noise(s, 422, fx_scale=0.75, fy_scale=18.0, beta=0.95, max_freq=340.0)
    fissure = np.clip(cracks_b * 0.78 + np.clip((-bark_v - 0.18) * 2.2, 0.0, 1.0) * 0.55, 0.0, 1.0)
    h = 0.50 + (ridges_b - 0.3) * 0.28 + bark_v * 0.20 + bark_fine * 0.10 - fissure * 0.24

    yy = np.arange(s, dtype=np.float32)[:, None] / s
    rgb = np.empty((s, s, 3), dtype=np.float32)
    base_warm = np.clip((yy - 0.55) / 0.40, 0.0, 1.0)
    rgb[:, :, 0] = 52.0 + base_warm * 26.0 + bark_v * 20.0 + bark_fine * 14.0 + (ridges_b - 0.3) * 16.0
    rgb[:, :, 1] = 40.0 + base_warm * 20.0 + bark_v * 15.0 + bark_fine * 11.0 + (ridges_b - 0.3) * 12.0
    rgb[:, :, 2] = 24.0 + base_warm * 12.0 + bark_v * 9.0 + bark_fine * 7.0 + (ridges_b - 0.3) * 7.0
    rgb *= (1.0 - fissure * 0.52)[:, :, None]
    # Coastal moss creeping up bottom 8% root collar
    moss_edge = 0.915 + (periodic_noise(s, 423, 5.0, 36.0, 1.45) - 0.5) * 0.06
    moss_m = np.clip((yy - moss_edge) / 0.032, 0.0, 1.0)
    rgb = rgb * (1.0 - moss_m[:, :, None]) + np.array([72, 82, 38], dtype=np.float32) * moss_m[:, :, None]

    shaded, _, _ = height_shade(rgb, h.astype(np.float32), bump_strength=26.0, ao_strength=0.54, edge_wear=0.10, spec_strength=0.05)
    save_tex("tel_trunk01", shaded)


def build_tel_wl04() -> None:
    """Weathered moss-stained Republic Restoration Facility exterior military bunker steel doors & sill beam."""
    s = 1024
    rgb, h = make_metal_canvas(s, (74, 82, 68), seed=430, vertical_brush=True, grain_amp=9.0, mottle_amp=14.0, warm_grime=0.22)
    # Dark heavy horizontal steel sill beam along bottom (`y=0.92..1.0`)
    m_sill = carve_rect_bevel(h, 0.0, 0.915, 1.0, 1.0, delta=-0.16, bevel_px=6)
    rgb = rgb * (1.0 - m_sill[:, :, None] * 0.65) + np.array([26, 28, 28], dtype=np.float32) * (m_sill[:, :, None] * 0.65)
    for yf in (0.935, 0.960, 0.982):
        carve_hline(h, yf, width_px=4, depth=0.14)
    # Heavy dark perimeter frame & twin armored olive bunker door slabs
    carve_vline(h, 0.015, width_px=8, depth=0.24, y0_f=0.0, y1_f=0.915)
    carve_vline(h, 0.495, width_px=10, depth=0.26, y0_f=0.0, y1_f=0.915)
    carve_vline(h, 0.985, width_px=8, depth=0.24, y0_f=0.0, y1_f=0.915)
    for bx in (0.0, 0.50):
        carve_rect_bevel(h, bx + 0.035, 0.02, bx + 0.465, 0.895, delta=0.08, bevel_px=8)
        # Twin upper vertical recessed pill-slots per slab
        for sx in (bx + 0.135, bx + 0.365):
            mp = carve_pill(h, sx - 0.034, 0.06, sx + 0.034, 0.38, delta=-0.16, bevel_px=8)
            rgb -= mp[:, :, None] * 18.0
        # Top-center stencil nameplate & side hinge plates
        carve_rect_bevel(h, bx + 0.21, 0.028, bx + 0.31, 0.062, delta=-0.10, bevel_px=3)
        carve_rect_bevel(h, bx + 0.042, 0.78, bx + 0.078, 0.86, delta=0.10, bevel_px=3)
    # Weathering: damp coastal moss & vertical rain streaks running down panels
    rain = periodic_anisotropic_noise(s, 431, fx_scale=0.6, fy_scale=8.5, beta=1.35)
    moss = np.clip((periodic_noise(s, 432, 4.0, 36.0, 1.5) - 0.46) * 2.2, 0.0, 1.0) * 0.42
    rgb[:, :, 0] = rgb[:, :, 0] * (1.0 - moss) + 46.0 * moss + rain * 6.0
    rgb[:, :, 1] = rgb[:, :, 1] * (1.0 - moss) + 64.0 * moss + rain * 6.0
    rgb[:, :, 2] = rgb[:, :, 2] * (1.0 - moss) + 38.0 * moss + rain * 5.0

    shaded, _, _ = height_shade(rgb, h, bump_strength=19.0, ao_strength=0.48, edge_wear=0.15, spec_strength=0.12)
    save_tex("tel_wl04", shaded)


def build_tel_wl10() -> None:
    """Military Base reinforced cast-duracrete bunker wall w/ central lighter pilaster band."""
    s = 1024
    rgb, h = make_metal_canvas(s, (96, 98, 88), seed=435, vertical_brush=True, grain_amp=6.5, mottle_amp=11.0, warm_grime=0.10)
    # Central raised lighter concrete/alloy pilaster band (`x=0.31..0.69`)
    mp = carve_rect_bevel(h, 0.31, 0.0, 0.69, 1.0, delta=0.07, bevel_px=8)
    rgb = rgb * (1.0 - mp[:, :, None] * 0.30) + np.array([124, 125, 114], dtype=np.float32) * (mp[:, :, None] * 0.30)
    carve_vline(h, 0.31, width_px=4, depth=0.14)
    carve_vline(h, 0.69, width_px=4, depth=0.14)
    # Subtle horizontal bunker pour-seam reveals & tie bolts
    for yf in (0.25, 0.50, 0.75):
        carve_hline(h, yf, width_px=2, depth=0.06)
    for bx in (0.15, 0.85):
        for by in (0.14, 0.62):
            carve_bolt(h, rgb, bx, by, r_px=5.0, recessed=True)
    shaded, _, _ = height_shade(rgb, h, bump_strength=15.0, ao_strength=0.38, edge_wear=0.10, spec_strength=0.09)
    save_tex("tel_wl10", shaded)


def build_tel_wl09() -> None:
    """Military Base twin bolted slate-olive bunker bulkhead bays w/ vertical louver tracks & bottom vents."""
    s = 1024
    rgb, h = make_metal_canvas(s, (90, 90, 84), seed=438, vertical_brush=True, grain_amp=7.0, mottle_amp=9.0, warm_grime=0.10)
    for xf in (0.004, 0.498, 0.506, 0.996):
        carve_vline(h, xf, width_px=5, depth=0.20)
    carve_hline(h, 0.015, width_px=4, depth=0.14)
    carve_hline(h, 0.875, width_px=4, depth=0.14)
    for bx in (0.0, 0.50):
        carve_vline(h, bx + 0.042, width_px=4, depth=0.15, y0_f=0.02, y1_f=0.87)
        carve_vline(h, bx + 0.458, width_px=3, depth=0.12, y0_f=0.02, y1_f=0.87)
        for i in range(9):
            ny = 0.08 + i * 0.075
            carve_rect_bevel(h, bx + 0.065, ny, bx + 0.145, ny + 0.016, delta=-0.12, bevel_px=2)
        for i in range(3):
            vy = 0.90 + i * 0.025
            mv = carve_rect_bevel(h, bx + 0.21, vy, bx + 0.29, vy + 0.013, delta=-0.18, bevel_px=2)
            rgb -= mv[:, :, None] * 34.0
    shaded, _, _ = height_shade(rgb, h, bump_strength=17.0, ao_strength=0.42, edge_wear=0.13, spec_strength=0.12)
    save_tex("tel_wl09", shaded)


def build_tel_wl08() -> None:
    """Military Base bunker corridor wall w/ upper 9-slot ventilation row & twin riveted access doors."""
    s = 1024
    rgb, h = make_metal_canvas(s, (106, 106, 98), seed=440, vertical_brush=True, grain_amp=7.0, mottle_amp=9.0, warm_grime=0.10)
    # Upper row of 9 vertical recessed air-vent slots (`y=0.12..0.33`)
    for i in range(9):
        sx = 0.04 + i * 0.108
        mv = carve_rect_bevel(h, sx, 0.125, sx + 0.048, 0.335, delta=-0.18, bevel_px=5)
        rgb -= mv[:, :, None] * 26.0
    # Twin tall riveted bunker maintenance hatch doors (`x=0.18..0.41` & `0.68..0.91`, `y=0.39..0.97`)
    for (dx0, dx1) in ((0.18, 0.41), (0.68, 0.91)):
        carve_rect_bevel(h, dx0, 0.39, dx1, 0.97, delta=-0.06, bevel_px=5)
        carve_vline(h, dx0, width_px=5, depth=0.18, y0_f=0.39, y1_f=0.97)
        carve_vline(h, dx1, width_px=5, depth=0.18, y0_f=0.39, y1_f=0.97)
        carve_hline(h, 0.39, width_px=5, depth=0.18, x0_f=dx0, x1_f=dx1)
        carve_hline(h, 0.97, width_px=5, depth=0.18, x0_f=dx0, x1_f=dx1)
        # 3-bar access vent at bottom of each door
        for i in range(3):
            vy = 0.87 + i * 0.025
            mv = carve_rect_bevel(h, dx0 + 0.075, vy, dx1 - 0.075, vy + 0.013, delta=-0.18, bevel_px=2)
            rgb -= mv[:, :, None] * 38.0
        for bx in (dx0 + 0.025, dx1 - 0.025):
            for by in (0.43, 0.68, 0.93):
                carve_bolt(h, rgb, bx, by, r_px=4.0, recessed=True)
    shaded, _, _ = height_shade(rgb, h, bump_strength=17.0, ao_strength=0.42, edge_wear=0.13, spec_strength=0.12)
    save_tex("tel_wl08", shaded)


def build_tel_tr05() -> None:
    """Military Base & Force-Cage trim atlas: warm khaki-steel structural truss w/ twin chevron rows & ribbed base."""
    s = 1024
    rgb, h = make_metal_canvas(s, (124, 118, 108), seed=445, vertical_brush=False, grain_amp=6.5, mottle_amp=8.0, warm_grime=0.08)
    # 5 horizontal trim bands matching vanilla 1:1 (`0..0.22`, `0.22..0.41`, `0.41..0.58`, `0.58..0.82`, `0.82..1.00`)
    for yf in (0.01, 0.22, 0.41, 0.58, 0.82):
        carve_hline(h, yf, width_px=6, depth=0.20)
    # Band 1 (`y=0..0.22`): twin bolted vertical structural plates
    for xf in (0.06, 0.28, 0.50, 0.72, 0.94):
        carve_vline(h, xf, width_px=4, depth=0.15, y0_f=0.01, y1_f=0.22)
    # Band 2 (`y=0.22..0.41`): upward chevron A-truss struts
    im_c = Image.new("L", (s, s), 0)
    dr = ImageDraw.Draw(im_c)
    for k in range(4):
        cx = (k + 0.5) * 0.25
        # Upward A-chevron in band 2
        dr.line([(int((cx - 0.08) * s), int(0.38 * s)), (int((cx - 0.03) * s), int(0.25 * s)),
                 (int((cx + 0.03) * s), int(0.25 * s)), (int((cx + 0.08) * s), int(0.38 * s))], fill=255, width=10)
        # Downward V-chevron in band 3
        dr.line([(int((cx - 0.08) * s), int(0.44 * s)), (int((cx - 0.03) * s), int(0.55 * s)),
                 (int((cx + 0.03) * s), int(0.55 * s)), (int((cx + 0.08) * s), int(0.44 * s))], fill=255, width=10)
    chev = np.asarray(im_c.filter(ImageFilter.GaussianBlur(1.4)), dtype=np.float32) / 255.0
    h -= chev * 0.16
    rgb -= chev[:, :, None] * 18.0
    # Band 4 (`y=0.58..0.82`): clean horizontal riveted trim molding
    carve_hline(h, 0.70, width_px=4, depth=0.14)
    for bx in (0.28, 0.78):
        carve_rect_bevel(h, bx, 0.62, bx + 0.04, 0.67, delta=-0.12, bevel_px=2)
    # Band 5 (`y=0.82..1.00`): crisp corrugated horizontal steel plinth ribs
    yy = np.arange(s, dtype=np.float32)[:, None] / s
    in_b5 = yy >= 0.825
    rib = np.sin((yy - 0.825) * 2.0 * math.pi * 40.0)
    h = np.where(in_b5, h + rib * 0.07, h)
    rgb = np.where(in_b5[:, :, None], rgb * (0.86 + 0.20 * (0.5 + 0.5 * rib))[:, :, None], rgb)

    shaded, _, _ = height_shade(rgb, h, bump_strength=17.0, ao_strength=0.42, edge_wear=0.14, spec_strength=0.14)
    save_tex("tel_tr05", shaded)


def build_tel_tr06() -> None:
    """Military Base dark gunmetal technical console & vertical louver vent trim atlas."""
    s = 1024
    rgb, h = make_metal_canvas(s, (86, 86, 80), seed=446, vertical_brush=True, grain_amp=7.5, mottle_amp=9.0, warm_grime=0.12)
    for yf in (0.01, 0.24, 0.54, 0.74, 0.99):
        carve_hline(h, yf, width_px=7, depth=0.22)
    # Band 1: paired vertical dark exhaust slots
    for xf in (0.18, 0.30, 0.68, 0.80):
        mv = carve_pill(h, xf, 0.045, xf + 0.036, 0.195, delta=-0.24, bevel_px=4)
        rgb -= mv[:, :, None] * 68.0
    # Band 2: mechanical control relay boxes
    for bx in (0.06, 0.30, 0.56, 0.80):
        carve_rect_bevel(h, bx, 0.29, bx + 0.18, 0.49, delta=0.06, bevel_px=5)
        carve_rect_bevel(h, bx + 0.03, 0.33, bx + 0.09, 0.43, delta=-0.12, bevel_px=3)
    # Band 3: spaced oval slot apertures
    for i in range(10):
        sx = 0.03 + i * 0.097
        mv = carve_pill(h, sx, 0.585, sx + 0.028, 0.695, delta=-0.20, bevel_px=3)
        rgb -= mv[:, :, None] * 54.0
    # Band 4: 18 deep vertical cooling intake louvers
    for i in range(18):
        sx = 0.018 + i * 0.0545
        mv = carve_pill(h, sx, 0.78, sx + 0.028, 0.96, delta=-0.26, bevel_px=4)
        rgb -= mv[:, :, None] * 78.0
    shaded, _, _ = height_shade(rgb, h, bump_strength=18.0, ao_strength=0.46, edge_wear=0.14, spec_strength=0.15)
    save_tex("tel_tr06", shaded)


# ============================================================================
# 6. POLAR PLATEAU & SECRET JEDI ACADEMY (20 Textures — 1024x1024)
# ============================================================================

def make_jedi_marble_canvas(
    size: int,
    base_col: tuple[float, float, float],
    seed: int,
    vein_strength: float = 14.0,
    frost_amt: float = 0.25,
) -> tuple[np.ndarray, np.ndarray]:
    """Chiseled ancient Jedi frost-limestone & travertine stone w/ crisp mineral pitting, sedimentary grain & organic fissures."""
    macro = periodic_noise(size, seed + 1, 2.0, 18.0, 1.68) - 0.5
    mid = periodic_noise(size, seed + 2, 14.0, 76.0, 1.32) - 0.5
    micro = periodic_noise(size, seed + 3, 52.0, 360.0, 0.88) - 0.5
    # Subtle horizontal sedimentary limestone strata + fine hand-chiseled masonry tooth
    chisel = periodic_anisotropic_noise(size, seed + 8, fx_scale=4.5, fy_scale=0.85, beta=1.18, max_freq=220.0)
    # Organic natural stone mineral fissures via multi-octave ridged noise (NO concentric sine loops!)
    r1 = 1.0 - np.abs(periodic_noise(size, seed + 4, 3.0, 24.0, 1.62) * 2.0 - 1.0)
    r2 = 1.0 - np.abs(periodic_noise(size, seed + 6, 8.0, 56.0, 1.45) * 2.0 - 1.0)
    vein = np.power(np.clip(r1, 0.0, 1.0), 7.0) * 0.72 + np.power(np.clip(r2, 0.0, 1.0), 9.0) * 0.50
    # Pronounced chiseled travertine limestone micro-pores & speckled granite mineral crystals
    pore_mid = np.clip((0.23 - periodic_noise(size, seed + 9, 28.0, 140.0, 1.05)) * 4.8, 0.0, 1.0)
    fleck_d = np.clip((0.24 - (micro + 0.5)) * 4.6, 0.0, 1.0)
    fleck_l = np.clip(((micro + 0.5) - 0.76) * 4.4, 0.0, 1.0)

    rgb = np.empty((size, size, 3), dtype=np.float32)
    for c in range(3):
        rgb[:, :, c] = (
            base_col[c]
            + macro * 30.0
            + mid * 22.0
            + micro * 20.0
            + chisel * 9.5
            - pore_mid * 24.0
            - fleck_d * 22.0
            + fleck_l * 16.0
        )
    # Deeper glacial slate-blue mineral fissures
    rgb[:, :, 0] -= vein * (vein_strength * 1.30)
    rgb[:, :, 1] -= vein * (vein_strength * 0.96)
    rgb[:, :, 2] -= vein * (vein_strength * 0.65)
    if frost_amt > 0.0:
        fr = np.clip((periodic_noise(size, seed + 5, 6.0, 56.0, 1.40) - 0.50) * 2.2, 0.0, 1.0) * frost_amt
        rgb[:, :, 0] += fr * 10.0
        rgb[:, :, 1] += fr * 14.0
        rgb[:, :, 2] += fr * 18.0
    h = (
        0.50
        + macro * 0.056
        + mid * 0.042
        + micro * 0.036
        + chisel * 0.022
        - pore_mid * 0.068
        - fleck_d * 0.036
        - vein * 0.052
    )
    return np.clip(rgb, 0.0, 214.0), h.astype(np.float32)


def build_tel_ja05() -> None:
    """Chiseled glacial silver-blue ancient Jedi temple limestone slab (4,827 faces, 8x over 128px!)."""
    s = 1024
    rgb, h = make_jedi_marble_canvas(s, (168, 180, 192), seed=505, vein_strength=16.0, frost_amt=0.30)
    # Crisp monolithic ashlar slab bevel border & horizontal stone course line
    carve_hline(h, 0.005, width_px=5, depth=0.14)
    carve_hline(h, 0.500, width_px=4, depth=0.10)
    carve_vline(h, 0.005, width_px=5, depth=0.14)
    shaded, _, _ = height_shade(rgb, h, bump_strength=22.0, ao_strength=0.46, edge_wear=0.16, spec_strength=0.14, max_rgb=214.0)
    save_tex("tel_ja05", shaded, max_rgb=214.0)


def build_tel_ja11() -> None:
    """Warm chiseled taupe-sandstone interior temple paneling (3,129 faces)."""
    s = 1024
    rgb, h = make_jedi_marble_canvas(s, (112, 103, 104), seed=511, vein_strength=12.0, frost_amt=0.0)
    grain = periodic_anisotropic_noise(s, 512, fx_scale=0.8, fy_scale=9.0, beta=1.2)
    rgb += grain[:, :, None] * 10.0
    h += grain * 0.024
    shaded, _, _ = height_shade(rgb, h, bump_strength=22.0, ao_strength=0.48, edge_wear=0.14, spec_strength=0.10)
    save_tex("tel_ja11", shaded)


def build_tel_ja16() -> None:
    """4-tier Jedi Academy / Citadel metallic architectural grille & honeycomb atlas (3,100 faces / 6 mods!)."""
    s = 1024
    rgb, h = make_metal_canvas(s, (152, 159, 168), seed=516, vertical_brush=False, grain_amp=6.5, mottle_amp=6.0)
    yy, xx = np.mgrid[0:s, 0:s].astype(np.float32) / s
    # Band boundaries (`0..0.22`, `0.22..0.38`, `0.38..0.76`, `0.76..1.00`)
    for yf in (0.01, 0.22, 0.38, 0.76, 0.99):
        carve_hline(h, yf, width_px=6, depth=0.20)
    # Tier 1 (`y=0.02..0.21`): 24 vertical pill-slot intake grilles
    for i in range(24):
        sx = 0.012 + i * 0.0415
        mv = carve_pill(h, sx, 0.032, sx + 0.021, 0.202, delta=-0.26, bevel_px=3)
        rgb -= mv[:, :, None] * 116.0
    # Tier 2 (`y=0.23..0.37`): razor-sharp hexagonal honeycomb ventilation mesh!
    in_t2 = (yy >= 0.23) & (yy <= 0.37)
    hx = xx * 44.0
    hy = yy * 44.0 * 1.1547
    row = np.floor(hy)
    u = (hx + 0.5 * (row % 2)) % 1.0 - 0.5
    v = (hy % 1.0) - 0.5
    hd = np.maximum(np.abs(u), np.abs(u) * 0.5 + np.abs(v) * 0.866)
    hole = np.clip((0.36 - hd) / 0.07, 0.0, 1.0)
    h = np.where(in_t2, h - hole * 0.24, h)
    rgb = np.where(in_t2[:, :, None], rgb * (1.0 - hole[:, :, None] * 0.84) + 18.0 * hole[:, :, None], rgb)
    carve_vline(h, 0.50, width_px=8, depth=0.14, y0_f=0.22, y1_f=0.38)
    # Tier 3 (`y=0.39..0.75`): 4 perforated silver-alloy acoustic louver plates
    for c in range(4):
        x0 = 0.025 + c * 0.245
        carve_rect_bevel(h, x0, 0.41, x0 + 0.215, 0.73, delta=0.05, bevel_px=5)
        for r in range(8):
            ry = 0.435 + r * 0.034
            mv = carve_rect_bevel(h, x0 + 0.025, ry, x0 + 0.19, ry + 0.015, delta=-0.12, bevel_px=2)
            rgb -= mv[:, :, None] * 28.0
    # Tier 4 (`y=0.77..0.99`): fluted horizontal brushed silver architectural molding
    in_t4 = yy >= 0.77
    flute = np.sin((yy - 0.77) * 2.0 * math.pi * 22.0)
    h = np.where(in_t4, h + flute * 0.08, h)
    rgb = np.where(in_t4[:, :, None], rgb * (0.76 + 0.30 * (0.5 + 0.5 * flute))[:, :, None], rgb)

    shaded, _, _ = height_shade(rgb, h, bump_strength=18.0, ao_strength=0.44, edge_wear=0.16, spec_strength=0.20, max_rgb=216.0)
    save_tex("tel_ja16", shaded, max_rgb=216.0)


def build_tel_ja04() -> None:
    """Cool blue-slate brushed Jedi Academy modular armored wall plates w/ recessed latch handles."""
    s = 1024
    rgb, h = make_metal_canvas(s, (134, 146, 160), seed=504, vertical_brush=True, grain_amp=6.5, mottle_amp=8.0)
    carve_vline(h, 0.50, width_px=7, depth=0.22)
    carve_hline(h, 0.20, width_px=5, depth=0.16)
    carve_hline(h, 0.65, width_px=5, depth=0.16)
    # Recessed rectangular latch handles flanking the center seam
    for by in (0.20, 0.65):
        for (lx0, lx1) in ((0.415, 0.482), (0.518, 0.585)):
            m = carve_rect_bevel(h, lx0, by - 0.022, lx1, by + 0.022, delta=-0.16, bevel_px=4)
            rgb -= m[:, :, None] * 28.0
    shaded, _, _ = height_shade(rgb, h, bump_strength=16.0, ao_strength=0.40, edge_wear=0.14, spec_strength=0.16)
    save_tex("tel_ja04", shaded)


def build_tel_ja08() -> None:
    """Sculpted Polar Academy stone-alloy frieze wall w/ twin raised bevel cornice ribs & inset dowels."""
    s = 1024
    rgb, h = make_jedi_marble_canvas(s, (144, 148, 152), seed=508, vein_strength=10.0, frost_amt=0.20)
    # Horizontal architectural joints & twin deeply carved relief cornice bands (`y=0.21..0.33` & `0.68..0.80`)
    for (y0, y1) in ((0.205, 0.325), (0.685, 0.805)):
        m = carve_rect_bevel(h, 0.0, y0, 1.0, y1, delta=0.20, bevel_px=11)
        rgb += m[:, :, None] * 12.0
        carve_hline(h, y0 - 0.010, width_px=7, depth=0.24)
        carve_hline(h, y1 + 0.010, width_px=7, depth=0.24)
        for bx in (0.16, 0.50, 0.84):
            carve_bolt(h, rgb, bx, 0.5 * (y0 + y1), r_px=10.5, recessed=True)
    for xf in (0.04, 0.34, 0.68):
        carve_vline(h, xf, width_px=5, depth=0.14)
    shaded, _, _ = height_shade(rgb, h, bump_strength=24.0, ao_strength=0.56, edge_wear=0.20, spec_strength=0.16, grime_drips=0.20, drip_seed=508)
    save_tex("tel_ja08", shaded)


def build_tel_ja14() -> None:
    """Ancient Jedi Academy deeply carved stone relief dado wall w/ upper flutes & 4 beveled trapezoidal plinth bosses."""
    s = 1024
    rgb, h = make_jedi_marble_canvas(s, (140, 144, 146), seed=514, vein_strength=13.0, frost_amt=0.16)
    carve_rect_bevel(h, 0.0, 0.055, 1.0, 0.135, delta=0.18, bevel_px=8)
    carve_hline(h, 0.045, width_px=7, depth=0.22)
    carve_hline(h, 0.145, width_px=8, depth=0.24)
    for yf in (0.26, 0.345):
        for (x0, x1) in ((0.03, 0.48), (0.52, 0.97)):
            m = carve_rect_bevel(h, x0, yf, x1, yf + 0.046, delta=-0.22, bevel_px=6)
            rgb -= m[:, :, None] * 24.0
    for i in range(4):
        cx = 0.125 + i * 0.25
        pts = [(cx - 0.075, 0.465), (cx + 0.075, 0.465), (cx + 0.105, 0.715), (cx - 0.105, 0.715)]
        boss = draw_poly_height(s, pts, fill=0.22, blur_r=4.0)
        h += boss
        rgb += boss[:, :, None] * 14.0
    shaded, _, _ = height_shade(rgb, h, bump_strength=24.0, ao_strength=0.56, edge_wear=0.20, spec_strength=0.16, grime_drips=0.22, drip_seed=514)
    save_tex("tel_ja14", shaded)


def build_tel_ja01() -> None:
    """Fluted vertical glacial ice-blue stone/marble architectural wall panels w/ deep V-grooves."""
    s = 1024
    rgb, h = make_jedi_marble_canvas(s, (138, 158, 178), seed=501, vein_strength=16.0, frost_amt=0.28)
    for xf in (0.004, 0.25, 0.50, 0.75, 0.996):
        carve_vline(h, xf, width_px=8, depth=0.25)
    for i in range(4):
        x0 = i * 0.25
        carve_rect_bevel(h, x0 + 0.025, 0.0, x0 + 0.225, 1.0, delta=0.07, bevel_px=8)
    shaded, _, _ = height_shade(rgb, h, bump_strength=22.0, ao_strength=0.50, edge_wear=0.18, spec_strength=0.16, max_rgb=214.0)
    save_tex("tel_ja01", shaded, max_rgb=214.0)


def build_tel_ja13() -> None:
    """Ancient Jedi temple stone frieze wall: frosted upper ice band, deeply carved dentil row & chiseled limestone wall."""
    s = 1024
    rgb, h = make_jedi_marble_canvas(s, (172, 175, 180), seed=513, vein_strength=14.0, frost_amt=0.20)
    yy = np.arange(s, dtype=np.float32)[:, None] / s
    in_top = (yy < 0.34).astype(np.float32)
    ice_col = np.array([122, 134, 144], dtype=np.float32)[None, None, :]
    frost_drip = np.clip((yy - 0.16) / 0.16, 0.0, 1.0) * in_top
    rgb = rgb * (1.0 - in_top[:, :, None] * 0.48) + ice_col * (in_top[:, :, None] * 0.48) - frost_drip[:, :, None] * 30.0
    carve_rect_bevel(h, 0.0, 0.33, 1.0, 0.44, delta=0.16, bevel_px=6)
    for i in range(24):
        dx = 0.008 + i * 0.0415
        m = carve_rect_bevel(h, dx, 0.365, dx + 0.022, 0.425, delta=-0.24, bevel_px=3)
        rgb -= m[:, :, None] * 52.0
    carve_hline(h, 0.445, width_px=8, depth=0.24)
    sh = np.exp(-np.maximum(0.0, yy - 0.445) / 0.075) * (yy >= 0.445)
    rgb -= sh[:, :, None] * 34.0
    shaded, _, _ = height_shade(rgb, h, bump_strength=24.0, ao_strength=0.54, edge_wear=0.18, spec_strength=0.16, max_rgb=214.0, grime_drips=0.20, drip_seed=513)
    save_tex("tel_ja13", shaded, max_rgb=214.0)


def build_tel_ja20() -> None:
    """Grand Jedi Academy sanctuary ashlar stone wall w/ 4 deeply sculpted upper frieze bosses & pillar relief bands."""
    s = 1024
    rgb, h = make_jedi_marble_canvas(s, (132, 142, 150), seed=520, vein_strength=15.0, frost_amt=0.20)
    for i in range(4):
        cx = 0.125 + i * 0.25
        boss = draw_poly_height(s, [(cx - 0.045, 0.06), (cx + 0.045, 0.06), (cx + 0.065, 0.19), (cx - 0.065, 0.19)], fill=0.16, blur_r=4.0)
        h += boss
    carve_hline(h, 0.215, width_px=8, depth=0.24)
    carve_hline(h, 0.845, width_px=7, depth=0.22)
    for xf in (0.04, 0.25, 0.50, 0.75):
        carve_vline(h, xf, width_px=5, depth=0.14, y0_f=0.22, y1_f=0.84)
    shaded, _, _ = height_shade(rgb, h, bump_strength=23.0, ao_strength=0.54, edge_wear=0.18, spec_strength=0.14, grime_drips=0.22, drip_seed=520)
    save_tex("tel_ja20", shaded)


def build_tel_ja18() -> None:
    """Layered Polar Academy architectural pillar cornice: chiseled ashlar, deeply fluted molding, dark slate & shadow plinth."""
    s = 1024
    rgb, h = make_jedi_marble_canvas(s, (132, 146, 154), seed=518, vein_strength=14.0, frost_amt=0.20)
    yy = np.arange(s, dtype=np.float32)[:, None] / s
    for xf in (0.14, 0.42, 0.72):
        carve_vline(h, xf, width_px=6, depth=0.20, y0_f=0.0, y1_f=0.24)
    in_b2 = (yy >= 0.24) & (yy < 0.46)
    fl2 = np.sin((yy - 0.24) * 2.0 * math.pi * 24.0)
    h = np.where(in_b2, 0.58 + fl2 * 0.12, h)
    rgb = np.where(in_b2[:, :, None], np.array([154, 166, 172], dtype=np.float32) * (0.70 + 0.34 * (0.5 + 0.5 * fl2))[:, :, None], rgb)
    in_b3 = (yy >= 0.46) & (yy < 0.78)
    dark_m, dark_h = make_jedi_marble_canvas(s, (60, 74, 76), seed=519, vein_strength=15.0, frost_amt=0.04)
    rgb = np.where(in_b3[:, :, None], dark_m, rgb)
    h = np.where(in_b3, dark_h, h)
    for xf in (0.04, 0.26, 0.52, 0.78):
        carve_vline(h, xf, width_px=7, depth=0.22, y0_f=0.46, y1_f=0.78)
    in_b4 = yy >= 0.78
    fl4 = np.sin((yy - 0.78) * 2.0 * math.pi * 28.0)
    h = np.where(in_b4, 0.40 + fl4 * 0.11, h)
    rgb = np.where(in_b4[:, :, None], np.array([44, 52, 54], dtype=np.float32) * (0.60 + 0.44 * (0.5 + 0.5 * fl4))[:, :, None], rgb)
    for yf in (0.24, 0.46, 0.78):
        carve_hline(h, yf, width_px=8, depth=0.25)

    shaded, _, _ = height_shade(rgb, h.astype(np.float32), bump_strength=24.0, ao_strength=0.58, edge_wear=0.20, spec_strength=0.18, grime_drips=0.24, drip_seed=518)
    save_tex("tel_ja18", shaded)


def build_tel_ja03() -> None:
    """Dark brushed blue-steel Polar Academy structural beam w/ recessed lower vertical louver ribs (8x over 128px!)."""
    s = 1024
    rgb, h = make_metal_canvas(s, (84, 98, 114), seed=503, vertical_brush=False, grain_amp=7.5, mottle_amp=8.0)
    for yf in (0.04, 0.41, 0.52, 0.96):
        carve_hline(h, yf, width_px=8, depth=0.22)
    # Deep shadow trough between upper & lower beam flanges (`y=0.42..0.52`)
    mt = carve_rect_bevel(h, 0.0, 0.42, 1.0, 0.52, delta=-0.22, bevel_px=6)
    rgb -= mt[:, :, None] * 38.0
    # 8 recessed vertical structural louver slots in lower flange (`y=0.61..0.88`)
    for i in range(8):
        sx = 0.06 + i * 0.118
        mv = carve_rect_bevel(h, sx, 0.61, sx + 0.052, 0.88, delta=-0.20, bevel_px=5)
        rgb -= mv[:, :, None] * 32.0
    shaded, _, _ = height_shade(rgb, h, bump_strength=18.0, ao_strength=0.44, edge_wear=0.16, spec_strength=0.18)
    save_tex("tel_ja03", shaded)


def build_tel_ja06() -> None:
    """Iconic Polar Jedi Academy pale frost-marble arched sanctuary wall panel w/ carved U-arch molding."""
    s = 1024
    rgb, h = make_jedi_marble_canvas(s, (186, 196, 206), seed=506, vein_strength=10.0, frost_amt=0.28)
    # Center vertical joint & outer frame seams
    carve_vline(h, 0.50, width_px=5, depth=0.14)
    carve_hline(h, 0.23, width_px=4, depth=0.11, x0_f=0.12, x1_f=0.88)
    # Carved semicircular U-arch recessed molding frame (`cx=0.5, cy=0.54, R=0.39`)
    yy, xx = np.mgrid[0:s, 0:s].astype(np.float32) / s
    # Distance to U-shape contour (vertical legs from y=0..0.54 at x=0.11 & 0.89 + bottom semicircle)
    dx_leg = np.minimum(np.abs(xx - 0.11), np.abs(xx - 0.89))
    d_arc = np.abs(np.sqrt((xx - 0.50) ** 2 + (yy - 0.54) ** 2) - 0.39)
    d_u = np.where(yy <= 0.54, dx_leg, d_arc)
    # Double molded stone torus arch groove + raised bead
    groove_out = np.exp(-((d_u - 0.036) / 0.010) ** 2)
    groove_in = np.exp(-((d_u + 0.000) / 0.010) ** 2)
    bead = np.exp(-((d_u - 0.018) / 0.012) ** 2)
    h = h - (groove_out + groove_in) * 0.22 + bead * 0.14
    rgb -= (groove_out + groove_in)[:, :, None] * 26.0
    # Upper fluted keystone recesses along top lintel (`y=0.04..0.18`)
    for i in range(10):
        kx = 0.16 + i * 0.072
        mk = carve_rect_bevel(h, kx, 0.04, kx + 0.038, 0.18, delta=-0.12, bevel_px=4)
        rgb -= mk[:, :, None] * 14.0
    shaded, _, _ = height_shade(rgb, h, bump_strength=22.0, ao_strength=0.48, edge_wear=0.16, spec_strength=0.16, max_rgb=214.0)
    save_tex("tel_ja06", shaded, max_rgb=214.0)


def build_tel_ja02() -> None:
    """Layered dark blue-slate horizontal steel/stone cladding w/ upper dual vent-latch pairs & recessed kick bays."""
    s = 1024
    rgb, h = make_metal_canvas(s, (124, 136, 149), seed=502, vertical_brush=False, grain_amp=6.5, mottle_amp=8.0)
    for yf in (0.18, 0.36, 0.58, 0.78, 0.96):
        carve_hline(h, yf, width_px=6, depth=0.18)
    # Twin upper 3-bar access latches (`x=0.21` & `0.73`)
    for bx in (0.21, 0.71):
        for i in range(3):
            vy = 0.035 + i * 0.036
            mv = carve_rect_bevel(h, bx, vy, bx + 0.075, vy + 0.018, delta=-0.16, bevel_px=2)
            rgb -= mv[:, :, None] * 34.0
    # Lower twin dark kick-plate recesses (`y=0.80..0.95`)
    for (x0, x1) in ((0.03, 0.48), (0.52, 0.97)):
        mk = carve_rect_bevel(h, x0, 0.80, x1, 0.95, delta=-0.14, bevel_px=6)
        rgb -= mk[:, :, None] * 24.0
    shaded, _, _ = height_shade(rgb, h, bump_strength=17.0, ao_strength=0.40, edge_wear=0.14, spec_strength=0.16)
    save_tex("tel_ja02", shaded)


def build_tel_ja07() -> None:
    """Crisp pale silver-white Jedi Academy hangar precision interlocking architectural plating."""
    s = 1024
    rgb, h = make_metal_canvas(s, (186, 192, 200), seed=507, vertical_brush=True, grain_amp=5.0, mottle_amp=6.0)
    # Precision geometric interlocking grid seams matching vanilla `tel_ja07`
    for xf in (0.04, 0.16, 0.32, 0.48, 0.62, 0.78, 0.94):
        carve_vline(h, xf, width_px=4, depth=0.15)
    for yf in (0.08, 0.24, 0.42, 0.56, 0.74, 0.88):
        carve_hline(h, yf, width_px=4, depth=0.14)
    # Recessed narrow vertical & horizontal diagnostic slots
    for (x0, y0, x1, y1) in ((0.21, 0.12, 0.27, 0.21), (0.68, 0.46, 0.86, 0.51), (0.18, 0.62, 0.44, 0.68), (0.52, 0.78, 0.74, 0.84)):
        m = carve_rect_bevel(h, x0, y0, x1, y1, delta=-0.12, bevel_px=4)
        rgb -= m[:, :, None] * 18.0
    shaded, _, _ = height_shade(rgb, h, bump_strength=15.0, ao_strength=0.34, edge_wear=0.10, spec_strength=0.16, max_rgb=214.0)
    save_tex("tel_ja07", shaded, max_rgb=214.0)


def build_tel_ja12() -> None:
    """Honed pale frost-marble Polar Academy coffered dome/wall tile w/ 4 curved quadrant reliefs."""
    s = 1024
    rgb, h = make_jedi_marble_canvas(s, (194, 200, 206), seed=512, vein_strength=8.0, frost_amt=0.25)
    yy, xx = np.mgrid[0:s, 0:s].astype(np.float32) / s
    # Rounded outer tile boundary & 4 subtle recessed corner quadrants creating center 4-point star relief
    for qx in (0.02, 0.98):
        for qy in (0.02, 0.98):
            d = np.sqrt((xx - qx) ** 2 + (yy - qy) ** 2)
            ring = np.exp(-((d - 0.44) / 0.012) ** 2)
            h -= ring * 0.10
            rgb -= ring[:, :, None] * 12.0
    carve_vline(h, 0.50, width_px=3, depth=0.07)
    carve_hline(h, 0.50, width_px=3, depth=0.07)
    # Dark outer rounded corner spandrels matching vanilla `tel_ja12`
    cx, cy = np.abs(xx - 0.5), np.abs(yy - 0.5)
    qx, qy = np.maximum(cx - 0.36, 0.0), np.maximum(cy - 0.36, 0.0)
    corner = np.clip((np.sqrt(qx * qx + qy * qy) - 0.14) / 0.015, 0.0, 1.0)
    rgb = rgb * (1.0 - corner[:, :, None] * 0.38) + np.array([128, 134, 142], dtype=np.float32) * (corner[:, :, None] * 0.38)
    shaded, _, _ = height_shade(rgb, h, bump_strength=14.0, ao_strength=0.28, edge_wear=0.08, spec_strength=0.14, max_rgb=214.0)
    save_tex("tel_ja12", shaded, max_rgb=214.0)


def build_tel_ja19() -> None:
    """Polar Academy ice-rimmed floor/catwalk transition: sparkling glacial ice bank over heavy dark floor grate."""
    s = 1024
    # Top half (`y=0..0.42`): crystalline blue-white glacial ice & packed wind-blown snow
    ice_rgb, ice_h = make_jedi_marble_canvas(s, (182, 198, 210), seed=519, vein_strength=14.0, frost_amt=0.38)
    # Bottom half (`y=0.42..1.00`): heavy dark corrugated cast-iron floor grating
    grate_rgb, grate_h = make_metal_canvas(s, (86, 94, 88), seed=521, vertical_brush=False, grain_amp=8.0, mottle_amp=10.0)
    yy, xx = np.mgrid[0:s, 0:s].astype(np.float32) / s
    # Heavy horizontal grate bars + vertical cross ribs
    h_bar = np.sin(yy * 2.0 * math.pi * 30.0)
    v_rib = np.abs(((xx * 10.0) % 1.0) - 0.5) < 0.08
    grate_h = np.where(v_rib, 0.58, 0.36 + 0.16 * np.clip(h_bar, -1.0, 1.0))
    grate_rgb = np.where(v_rib[:, :, None], grate_rgb * 0.95, grate_rgb * (0.35 + 0.65 * (0.5 + 0.5 * h_bar))[:, :, None])
    # Organic frost-draped boundary line around `y=0.42`
    edge_y = 0.42 + (periodic_noise(s, 522, 3.0, 24.0, 1.5) - 0.5) * 0.045
    is_ice = np.clip((edge_y - yy) / 0.025, 0.0, 1.0)
    rgb = grate_rgb * (1.0 - is_ice[:, :, None]) + ice_rgb * is_ice[:, :, None]
    h = grate_h * (1.0 - is_ice) + (ice_h + 0.12) * is_ice
    shaded, _, _ = height_shade(rgb, h.astype(np.float32), bump_strength=18.0, ao_strength=0.44, edge_wear=0.14, spec_strength=0.16, max_rgb=214.0)
    save_tex("tel_ja19", shaded, max_rgb=214.0)


def build_tel_fl09() -> None:
    """Chiseled coarse granite-limestone Polar Academy sanctuary walkway flags (`262tel` foreground dojo floor!)."""
    s = 1024
    rgb, h = make_jedi_marble_canvas(s, (156, 159, 164), seed=529, vein_strength=13.0, frost_amt=0.18)
    # Pronounced coarse granite mineral flecks & pitted bush-hammered limestone tooth
    fleck_d = periodic_noise(s, 530, 44.0, 320.0, 0.90)
    fleck_l = periodic_noise(s, 531, 44.0, 320.0, 0.90)
    pit_d = np.clip((0.26 - fleck_d) * 4.2, 0.0, 1.0)
    lit_l = np.clip((fleck_l - 0.74) * 4.0, 0.0, 1.0)
    rgb -= pit_d[:, :, None] * 32.0
    rgb += lit_l[:, :, None] * 24.0
    h = h - pit_d * 0.055 + lit_l * 0.024
    # Crisp large-format beveled limestone flagstone expansion joints
    for yf in (0.004, 0.500):
        carve_hline(h, yf, width_px=5, depth=0.16)
    for xf in (0.004, 0.500):
        carve_vline(h, xf, width_px=5, depth=0.16)
    shaded, _, _ = height_shade(rgb, h, bump_strength=23.0, ao_strength=0.50, edge_wear=0.16, spec_strength=0.14, max_rgb=212.0)
    save_tex("tel_fl09", shaded, max_rgb=212.0)


def build_tel_fl03() -> None:
    """Dark blue-green chiseled interlocking ashlar slate courtyard floor tiles (`262tel` dojo ring!)."""
    s = 1024
    rgb, h = make_jedi_marble_canvas(s, (62, 68, 69), seed=533, vein_strength=14.0, frost_amt=0.05)
    # Iconic interlocking ashlar stone tile pattern matching vanilla `tel_fl03` 1:1 with deep crisp beveled mortar joints
    im_s = Image.new("L", (s, s), 0)
    dr = ImageDraw.Draw(im_s)
    for yf in (0.005, 0.25, 0.50, 0.75, 0.995):
        dr.line([(0, int(yf * s)), (s, int(yf * s))], fill=255, width=9)
    for xf in (0.005, 0.50, 0.995):
        dr.line([(int(xf * s), 0), (int(xf * s), s)], fill=255, width=9)
    for xf, y0, y1 in (
        (0.24, 0.0, 0.25), (0.76, 0.0, 0.25),
        (0.14, 0.25, 0.50), (0.36, 0.25, 0.50), (0.64, 0.25, 0.50), (0.86, 0.25, 0.50),
        (0.24, 0.50, 0.75), (0.76, 0.50, 0.75),
        (0.14, 0.75, 1.00), (0.36, 0.75, 1.00), (0.64, 0.75, 1.00), (0.86, 0.75, 1.00),
    ):
        dr.line([(int(xf * s), int(y0 * s)), (int(xf * s), int(y1 * s))], fill=255, width=9)
    seam = np.asarray(im_s.filter(ImageFilter.GaussianBlur(1.5)), dtype=np.float32) / 255.0
    h -= seam * 0.26
    rgb -= seam[:, :, None] * 28.0
    yy, xx = np.mgrid[0:s, 0:s]
    tile_id = (yy // 256) * 5 + (xx // 256)
    rgb += (((tile_id * 19) % 7) - 3).astype(np.float32)[:, :, None] * 3.0
    shaded, _, _ = height_shade(rgb, h, bump_strength=24.0, ao_strength=0.58, edge_wear=0.22, spec_strength=0.16)
    save_tex("tel_fl03", shaded)


def build_tel_snw() -> None:
    """Seamless high-contrast wind-sculpted Polar Plateau sastrugi snowdrifts & icy snowpack grain (zero sunlit washout)."""
    s = 1024
    # Sharp sculpted wind-blown sastrugi snowdrifts + crunchy snowpack hollows
    drift = periodic_anisotropic_noise(s, 540, fx_scale=3.4, fy_scale=0.85, beta=1.55, max_freq=36.0)
    ripple = periodic_anisotropic_noise(s, 541, fx_scale=6.2, fy_scale=1.5, beta=1.25, max_freq=120.0)
    crust = periodic_noise(s, 544, 14.0, 72.0, 1.35) - 0.5
    powder = periodic_noise(s, 542, 48.0, 340.0, 0.90) - 0.5
    sparkle = periodic_noise(s, 543, 120.0, 380.0, 0.80)

    # Sharp sculpted sastrugi crest ridges so Polar sunlight carves real visible 3D snow topography!
    sastrugi = np.sign(drift) * np.power(np.abs(drift), 0.78)
    h = 0.50 + sastrugi * 0.36 + ripple * 0.16 + crust * 0.12 + powder * 0.09
    rgb = np.empty((s, s, 3), dtype=np.float32)
    trough = np.clip(-sastrugi * 0.75 - ripple * 0.45 - crust * 0.5, 0.0, 1.0)
    # Deliberately grounded luminance (~168 mean, deep icy blue-slate troughs ~118-138) so bright Polar sun NEVER washes it flat white!
    rgb[:, :, 0] = 176.0 - trough * 54.0 + powder * 24.0 + crust * 16.0
    rgb[:, :, 1] = 182.0 - trough * 42.0 + powder * 24.0 + crust * 16.0
    rgb[:, :, 2] = 192.0 - trough * 24.0 + powder * 24.0 + crust * 16.0
    glint = np.clip((sparkle - 0.82) * 5.5, 0.0, 1.0)
    rgb += glint[:, :, None] * 18.0

    shaded, _, _ = height_shade(rgb, h.astype(np.float32), bump_strength=24.0, ao_strength=0.38, edge_wear=0.10, spec_strength=0.18, max_rgb=208.0)
    save_tex("tel_snw", shaded, max_rgb=208.0)


def build_tel_mont() -> None:
    """Dark fractured glaciated polar mountain ice-crag rock (`261tel`)."""
    s = 1024
    macro = periodic_noise(s, 550, 2.0, 16.0, 1.75)
    v_crag = periodic_anisotropic_noise(s, 551, fx_scale=0.65, fy_scale=6.0, beta=1.35)
    fine = periodic_noise(s, 552, 24.0, 180.0, 1.15) - 0.5
    ridge = 1.0 - np.abs(periodic_noise(s, 553, 4.0, 32.0, 1.55) * 2.0 - 1.0)
    cracks = np.power(np.clip(1.0 - ridge, 0.0, 1.0), 3.4)
    h = 0.50 + (macro - 0.5) * 0.36 + v_crag * 0.16 + fine * 0.10 - cracks * 0.22

    # Dark icy obsidian-slate mountain rock w/ windblown snow streaks along central vertical ridge (1:1 vanilla)
    yy, xx = np.mgrid[0:s, 0:s].astype(np.float32) / s
    rgb = np.empty((s, s, 3), dtype=np.float32)
    rgb[:, :, 0] = 44.0 + (macro - 0.5) * 20.0 + v_crag * 12.0
    rgb[:, :, 1] = 46.0 + (macro - 0.5) * 22.0 + v_crag * 12.0
    rgb[:, :, 2] = 56.0 + (macro - 0.5) * 26.0 + v_crag * 14.0
    # Glaciated ice-sheen vertical chute matching vanilla `tel_mont` (`x~0.56`)
    chute = np.exp(-((xx - 0.58 + (macro - 0.5) * 0.12) / 0.18) ** 2) * np.clip(0.55 + (macro - 0.35), 0.0, 1.0)
    rgb = rgb * (1.0 - chute[:, :, None] * 0.65) + np.array([154, 158, 172], dtype=np.float32) * (chute[:, :, None] * 0.65)
    rgb *= (1.0 - cracks * 0.45)[:, :, None]

    shaded, _, _ = height_shade(rgb, h.astype(np.float32), bump_strength=22.0, ao_strength=0.46, edge_wear=0.14, spec_strength=0.16, max_rgb=212.0)
    save_tex("tel_mont", shaded, max_rgb=212.0)


# ============================================================================
# 6B. CITADEL CENTRAL MODULE ATRIUM TURF, FLORA, LILY PADS, GRATE & LIGHTS
# ============================================================================

def _dilate_cutout_rgb(rgb: np.ndarray, alpha: np.ndarray, passes: int = 8) -> np.ndarray:
    """Bleeds nearest solid RGB into transparent punchthrough pixels to prevent dark GPU mipmap/bilinear halos."""
    out = rgb.copy()
    valid = alpha >= 128
    for _ in range(passes):
        if bool(valid.all()):
            break
        acc = np.zeros_like(out)
        cnt = np.zeros(alpha.shape, dtype=np.float32)
        for dy, dx in ((-1, 0), (1, 0), (0, -1), (0, 1)):
            v_n = np.roll(np.roll(valid, dy, axis=0), dx, axis=1)
            r_n = np.roll(np.roll(out, dy, axis=0), dx, axis=1)
            acc += r_n * v_n[:, :, None]
            cnt += v_n.astype(np.float32)
        fill = (~valid) & (cnt > 0.0)
        if not bool(fill.any()):
            break
        out[fill] = acc[fill] / cnt[fill, None]
        valid = valid | fill
    return out


def build_tel_gr03() -> None:
    """2x2 heavy cast-iron/durasteel punchthrough slotted Citadel atrium walkway floor grate (`blending punchthrough`, at=0.4)."""
    s = 1024
    rgb, h = make_metal_canvas(s, (108, 108, 102), seed=603, vertical_brush=False, grain_amp=13.0, mottle_amp=18.0, warm_grime=0.22, scratches=180)
    yy, xx = np.mgrid[0:s, 0:s].astype(np.float32) / s

    # Exact 1:1 vanilla 2x2 outer + central heavy steel frame rails
    in_frame = (
        (xx < 0.032) | (xx > 0.968) | (np.abs(xx - 0.500) < 0.026)
        | (yy < 0.032) | (yy > 0.968) | (np.abs(yy - 0.500) < 0.026)
    )
    # Within each of the 4 quadrants: 2 vertical cross-stiffeners + 16 horizontal slotted grating rungs
    qx = np.where(xx < 0.50, (xx - 0.032) / 0.442, (xx - 0.526) / 0.442)
    qy = np.where(yy < 0.50, (yy - 0.032) / 0.442, (yy - 0.526) / 0.442)
    # Vertical sub-ribs dividing each quadrant into 3 slotted columns (matching vanilla `tel_gr03` 1:1!)
    v_rib = (np.abs(qx - 0.333) < 0.024) | (np.abs(qx - 0.667) < 0.024)
    # 16 horizontal slotted steel rungs per quadrant (~40% solid steel, ~60% open punchthrough holes!)
    n_rungs = 16
    rung_phase = (qy * n_rungs) % 1.0
    rung_dist = np.minimum(rung_phase, 1.0 - rung_phase)
    h_rung = rung_dist < 0.145

    solid = in_frame | v_rib | h_rung
    # 3D beveled bar height profile so every steel rung & frame bar catches realistic overhead metallic light
    bar_ridge = np.where(
        in_frame,
        0.72,
        np.where(v_rib, 0.64, np.where(h_rung, 0.58 + (1.0 - rung_dist / 0.145) * 0.10, 0.18)),
    ).astype(np.float32)
    h = np.where(solid, bar_ridge + (h - 0.5) * 0.35, 0.12).astype(np.float32)
    # Subtle welded frame groove along the 2x2 center split
    carve_vline(h, 0.500, width_px=3, depth=0.14)
    carve_hline(h, 0.500, width_px=3, depth=0.14)

    shaded, _, _ = height_shade(rgb, h, bump_strength=22.0, ao_strength=0.46, edge_wear=0.22, spec_strength=0.20, max_rgb=198.0)
    alpha = np.where(solid, 255, 0).astype(np.uint8)
    shaded = _dilate_cutout_rgb(shaded, alpha, passes=6)
    save_tex("tel_gr03", shaded, alpha, max_rgb=198.0)


def _render_atrium_turf(seed: int) -> np.ndarray:
    """Rich 4x tactile dark mossy-loam & sculpted Ithorian atrium clover/grass turf (`dan_grss` mean ~[40,56,30], bloom-safe <= 185)."""
    s = 1024
    rng = np.random.default_rng(seed + 19)
    macro = periodic_noise(s, seed + 1, 2.0, 14.0, 1.65)
    clump = periodic_noise(s, seed + 2, 12.0, 88.0, 1.22)
    grit = periodic_noise(s, seed + 3, 56.0, 360.0, 0.90) - 0.5

    # Multi-scale organic Ithorian soil beds: damp humus pockets, plush emerald moss cushions & cedar mulch flecks
    humus_m = np.clip((0.36 - periodic_noise(s, seed + 4, 2.0, 18.0, 1.58)) * 3.4, 0.0, 1.0)
    moss_m = np.clip((periodic_noise(s, seed + 5, 3.0, 24.0, 1.50) - 0.52) * 2.8, 0.0, 1.0) * (1.0 - humus_m * 0.65)
    mulch_speck = np.clip((periodic_noise(s, seed + 6, 48.0, 300.0, 0.90) - 0.78) * 4.5, 0.0, 1.0)

    rgb = np.empty((s, s, 3), dtype=np.float32)
    rgb[:, :, 0] = 28.0 + macro * 18.0 + clump * 12.0 + grit * 14.0
    rgb[:, :, 1] = 38.0 + macro * 24.0 + clump * 16.0 + grit * 16.0
    rgb[:, :, 2] = 20.0 + macro * 10.0 + clump * 8.0 + grit * 10.0
    # Damp rich dark humus earth pockets + warm bark mulch litter + lush mossy cushion sheen
    humus_col = np.array([34.0, 28.0, 18.0], dtype=np.float32)[None, None, :] + grit[:, :, None] * 14.0
    moss_col = np.array([30.0, 58.0, 24.0], dtype=np.float32)[None, None, :]
    rgb = rgb * (1.0 - humus_m[:, :, None] * 0.72) + humus_col * (humus_m[:, :, None] * 0.72)
    rgb = rgb * (1.0 - moss_m[:, :, None] * 0.50) + moss_col * (moss_m[:, :, None] * 0.50)
    rgb += mulch_speck[:, :, None] * np.array([28.0, 18.0, 8.0], dtype=np.float32)
    h = 0.28 + macro * 0.14 + clump * 0.10 + grit * 0.08 - humus_m * 0.08 + moss_m * 0.06

    # Per-pixel biome tint for 115,000+ dense fine curved atrium grass blades & delicate clover sprigs
    b_tint = np.ones((s, s, 3), dtype=np.float32)
    b_tint[:, :, 0] = 1.0 - moss_m * 0.18 - humus_m * 0.16
    b_tint[:, :, 1] = 1.0 + moss_m * 0.14 - humus_m * 0.18
    b_tint[:, :, 2] = 1.0 - moss_m * 0.06 - humus_m * 0.14

    layers = [
        (44000, 10, 22, (20, 34, 16), (34, 52, 22), 0.10, 0.25),  # deep shadow turf roots
        (44000, 9, 20, (34, 54, 24), (54, 76, 34), 0.22, 0.50),   # lush forest-emerald Ithorian turf
        (28000, 7, 16, (54, 76, 34), (82, 98, 46), 0.34, 0.72),   # sunlit clover/blade tips
    ]
    for count, lmin, lmax, c_lo, c_hi, h_add, h_thin in layers:
        x0 = rng.uniform(0.0, s, size=count).astype(np.float32)
        y0 = rng.uniform(0.0, s, size=count).astype(np.float32)
        keep = rng.random(count) < (1.0 - humus_m[y0.astype(np.int32) % s, x0.astype(np.int32) % s] * h_thin)
        x0, y0 = x0[keep], y0[keep]
        nk = len(x0)
        ang = rng.uniform(0.0, 2.0 * math.pi, size=nk).astype(np.float32)
        length = rng.uniform(float(lmin), float(lmax), size=nk).astype(np.float32)
        bend = rng.uniform(-0.48, 0.48, size=nk).astype(np.float32)
        tint = rng.uniform(0.0, 1.0, size=nk).astype(np.float32)
        dx, dy = np.cos(ang) * length, np.sin(ang) * length
        px, py = -dy * bend, dx * bend
        c0 = np.array(c_lo, dtype=np.float32)
        c1 = np.array(c_hi, dtype=np.float32)
        cols = (c0[None, :] * (1.0 - tint[:, None]) + c1[None, :] * tint[:, None]) * b_tint[y0.astype(np.int32) % s, x0.astype(np.int32) % s]
        for k in range(7):
            t = k / 6.0
            bx = (x0 + dx * t + px * (t * t)).astype(np.int32) % s
            by = (y0 + dy * t + py * (t * t)).astype(np.int32) % s
            st = 0.66 + 0.46 * t
            rgb[by, bx] = cols * st
            h[by, bx] = np.maximum(h[by, bx], 0.30 + h_add * (0.45 + 0.55 * t))
            if k < 4:
                bx2 = (bx + 1) % s
                rgb[by, bx2] = cols * (st * 0.88)
                h[by, bx2] = np.maximum(h[by, bx2], 0.28 + h_add * (0.35 + 0.45 * t))

    shaded, _, _ = height_shade(rgb, h.astype(np.float32), bump_strength=17.0, ao_strength=0.44, edge_wear=0.06, spec_strength=0.04, max_rgb=185.0)
    return shaded


def build_tel_atrium_turf_scoped() -> None:
    """Writes room-scoped 4x Ithorian atrium turf (`{room}__dan_grss.png`) strictly for the 4 Telos courtyard rooms (ZERO Dantooine bleed)."""
    shaded = _render_atrium_turf(seed=610)
    for room in ("203tell", "204telc", "220telf", "221tela"):
        save_tex(f"{room}__dan_grss", shaded, max_rgb=185.0)


def _render_atrium_flowers(seed: int) -> tuple[np.ndarray, np.ndarray]:
    """4 horizontal Ithorian botanical wildflower & grass-tuft punchthrough strips (`tel_flwr` / `{room}__dan_flwr`, at=0.65, bloom-safe <= 198)."""
    s = 1024
    rng = np.random.default_rng(seed)
    rgb = np.zeros((s, s, 3), dtype=np.float32)
    alpha = np.zeros((s, s), dtype=np.uint8)
    h = np.full((s, s), 0.35, dtype=np.float32)

    # 4 exact vanilla horizontal strips: violet blooms, crimson blooms, golden blooms, lush emerald grass/fern tufts
    bands = [
        (0, 256, [(118, 66, 148), (154, 96, 184), (174, 132, 194)], 1150),
        (256, 512, [(146, 38, 46), (178, 56, 62), (192, 92, 86)], 1150),
        (512, 768, [(154, 136, 38), (186, 166, 58), (196, 184, 92)], 1150),
        (768, 1024, [], 0),  # Row 3: pure lush emerald-olive atrium grass blades & fern fronds
    ]
    for y0, y1, flower_cols, n_blooms in bands:
        bh = y1 - y0
        # 1) Dense layered organic grass blades & leafy stems growing upward from bottom of band (seamless wrap in X!)
        for count, w_px, c_lo, c_hi, h_min, h_max, h_val in (
            (3200, 3, (22, 38, 16), (38, 58, 24), 0.42, 0.90, 0.46),
            (2800, 2, (36, 60, 24), (62, 88, 36), 0.36, 0.94, 0.56),
            (1800, 2, (56, 84, 34), (92, 114, 48), 0.28, 0.96, 0.64),
        ):
            x_base = rng.uniform(0.0, s, size=count).astype(np.float32)
            blade_h = rng.uniform(bh * h_min, bh * h_max, size=count).astype(np.float32)
            lean = rng.uniform(-34.0, 34.0, size=count).astype(np.float32)
            tint = rng.uniform(0.0, 1.0, size=count).astype(np.float32)
            c0 = np.array(c_lo, dtype=np.float32)
            c1 = np.array(c_hi, dtype=np.float32)
            cols = c0[None, :] * (1.0 - tint[:, None]) + c1[None, :] * tint[:, None]
            # Smooth cluster envelope along X so foliage silhouette has natural organic peaks/valleys matching vanilla!
            env = 0.78 + 0.22 * np.sin((x_base / s) * 2.0 * math.pi * 4.0 + y0 * 0.01)
            blade_h *= env
            for k in range(18):
                t = k / 17.0
                bx = (x_base + lean * (t * t)).astype(np.int32) % s
                by = np.clip((y1 - 1 - blade_h * t).astype(np.int32), y0 + 2, y1 - 1)
                sh = 0.64 + 0.46 * t
                hw = max(0, int(round(w_px * (1.0 - 0.65 * t))))
                for ox in range(-hw, hw + 1):
                    px = (bx + ox) % s
                    rgb[by, px] = cols * sh
                    alpha[by, px] = 255
                    h[by, px] = np.maximum(h[by, px], h_val + 0.08 * t)

        # 2) Organic foliage leaves & clustered Ithorian wildflower petals (Rows 0..2)
        im_r = Image.fromarray(np.clip(rgb[y0:y1], 0, 200).astype(np.uint8), mode="RGB")
        im_a = Image.fromarray(alpha[y0:y1], mode="L")
        dr_r = ImageDraw.Draw(im_r)
        dr_a = ImageDraw.Draw(im_a)
        # Small oval foliage leaf clusters across middle-lower band
        for _ in range(950):
            cx = int(rng.integers(0, s))
            cy = int(rng.integers(int(bh * 0.16), int(bh * 0.96)))
            rx = int(rng.integers(4, 11))
            ry = int(rng.integers(3, 8))
            col = (int(rng.integers(28, 66)), int(rng.integers(52, 98)), int(rng.integers(20, 42)))
            for shift in (0, -s, s):
                if -20 <= cx + shift <= s + 20:
                    dr_r.ellipse([cx + shift - rx, cy - ry, cx + shift + rx, cy + ry], fill=col)
                    dr_a.ellipse([cx + shift - rx, cy - ry, cx + shift + rx, cy + ry], fill=255)
        # Multi-petal wildflower clusters on Rows 0..2
        if flower_cols:
            for _ in range(n_blooms):
                cx = int(rng.integers(0, s))
                # Cluster blossoms naturally in upper-mid foliage canopy
                cy = int(rng.integers(int(bh * 0.12), int(bh * 0.84)))
                base_fc = flower_cols[int(rng.integers(0, len(flower_cols)))]
                r_b = int(rng.integers(4, 10))
                for shift in (0, -s, s):
                    if -20 <= cx + shift <= s + 20:
                        # 4 petals + warm golden stamen dot
                        for pang in (0, 90, 180, 270):
                            rad = math.radians(pang + int(rng.integers(0, 45)))
                            px = int(cx + shift + math.cos(rad) * (r_b * 0.55))
                            py = int(cy + math.sin(rad) * (r_b * 0.55))
                            pr = max(2, int(r_b * 0.62))
                            dr_r.ellipse([px - pr, py - pr, px + pr, py + pr], fill=base_fc)
                            dr_a.ellipse([px - pr, py - pr, px + pr, py + pr], fill=255)
                        dr_r.ellipse([cx + shift - 2, cy - 2, cx + shift + 2, cy + 2], fill=(192, 178, 92))
        rgb[y0:y1] = np.asarray(im_r, dtype=np.float32)
        alpha[y0:y1] = np.asarray(im_a, dtype=np.uint8)

    shaded, _, _ = height_shade(rgb, h, bump_strength=14.0, ao_strength=0.34, edge_wear=0.05, spec_strength=0.04, max_rgb=198.0)
    shaded = _dilate_cutout_rgb(shaded, alpha, passes=8)
    return shaded, alpha


def build_tel_flwr_all() -> None:
    """Writes `tel_flwr.png` (`203tell`) and room-scoped `{room}__dan_flwr.png` (`204telc`/`220telf`/`221tela`)."""
    shaded, alpha = _render_atrium_flowers(seed=620)
    save_tex("tel_flwr", shaded, alpha, max_rgb=198.0)
    for room in ("204telc", "220telf", "221tela"):
        save_tex(f"{room}__dan_flwr", shaded, alpha, max_rgb=198.0)


def _render_atrium_lilypads(seed: int) -> tuple[np.ndarray, np.ndarray]:
    """13 floating botanical V-notched Ithorian water lily pads matching vanilla `tel_nelp`/`dan_nelp` 1:1 (punchthrough at=0.44)."""
    s = 1024
    yy, xx = np.mgrid[0:s, 0:s].astype(np.float32) / s
    rgb = np.zeros((s, s, 3), dtype=np.float32)
    alpha = np.zeros((s, s), dtype=np.uint8)
    h = np.full((s, s), 0.30, dtype=np.float32)
    vein_noise = periodic_noise(s, seed + 2, 12.0, 96.0, 1.35) - 0.5
    mottle = periodic_noise(s, seed + 3, 4.0, 36.0, 1.50) - 0.5

    # Exact 1:1 vanilla pad placements (cx, cy, radius, notch_angle_deg, tone_shift) drawn back-to-front
    pads = [
        (0.11, 0.22, 0.085, 225.0, -4.0),
        (0.28, 0.35, 0.092, 130.0, -6.0),
        (0.41, 0.30, 0.088, 310.0, 2.0),
        (0.76, 0.16, 0.088, 45.0, -2.0),
        (0.87, 0.32, 0.070, 210.0, -5.0),
        (0.62, 0.32, 0.088, 25.0, 3.0),
        (0.23, 0.57, 0.102, 275.0, -3.0),
        (0.12, 0.77, 0.082, 290.0, 4.0),
        (0.28, 0.90, 0.076, 330.0, -1.0),
        (0.89, 0.65, 0.085, 195.0, 2.0),
        (0.71, 0.48, 0.145, 220.0, -4.0),
        (0.49, 0.49, 0.138, 175.0, 5.0),
        (0.62, 0.74, 0.162, 228.0, 3.0),
    ]
    for idx, (cx, cy, rad, notch_deg, tone) in enumerate(pads):
        dx = xx - cx
        dy = yy - cy
        r = np.sqrt(dx * dx + dy * dy)
        ang = np.arctan2(dy, dx)
        # Gentle organic scalloped lily-pad rim + radial V-notch cleft
        scallop = 1.0 + 0.032 * np.sin(ang * 7.0 + idx * 1.7) + 0.020 * np.cos(ang * 13.0 + idx)
        r_eff = r / (rad * scallop)
        notch_rad = math.radians(notch_deg)
        dang = np.abs(np.arctan2(np.sin(ang - notch_rad), np.cos(ang - notch_rad)))
        # Crisp V-shaped botanical cleft widening slightly from center to rim
        notch_w = 0.24 + 0.16 * np.clip(r_eff, 0.0, 1.0)
        in_notch = (dang < notch_w) & (r_eff > 0.08)
        in_pad = (r_eff <= 1.0) & (~in_notch)
        # Cast subtle dark contact shadow onto lower pads
        sh_mask = (r_eff <= 1.07) & (~in_notch) & (alpha > 128) & (~in_pad)
        rgb[sh_mask] *= 0.68

        # Botanical radial venation + upturned brownish-olive outer rim + cupped center dimple
        veins = np.power(np.clip(0.5 + 0.5 * np.cos(ang * 16.0 + vein_noise * 2.2), 0.0, 1.0), 4.0)
        rim = np.clip((r_eff - 0.84) / 0.16, 0.0, 1.0)
        center_dimple = np.exp(-((r_eff) / 0.18) ** 2)
        pad_h = 0.52 + 0.06 * rim - 0.08 * center_dimple + 0.05 * veins * (1.0 - rim) + mottle * 0.03
        pr = 74.0 + tone + mottle * 18.0 + veins * 16.0 + rim * 22.0 - center_dimple * 16.0
        pg = 88.0 + tone + mottle * 20.0 + veins * 20.0 - rim * 6.0 - center_dimple * 18.0
        pb = 44.0 + tone * 0.5 + mottle * 10.0 + veins * 8.0 - rim * 10.0 - center_dimple * 10.0

        rgb[:, :, 0] = np.where(in_pad, pr, rgb[:, :, 0])
        rgb[:, :, 1] = np.where(in_pad, pg, rgb[:, :, 1])
        rgb[:, :, 2] = np.where(in_pad, pb, rgb[:, :, 2])
        h = np.where(in_pad, pad_h, h)
        alpha = np.where(in_pad, 255, alpha).astype(np.uint8)

    shaded, _, _ = height_shade(rgb, h.astype(np.float32), bump_strength=18.0, ao_strength=0.38, edge_wear=0.08, spec_strength=0.14, max_rgb=194.0)
    shaded = _dilate_cutout_rgb(shaded, alpha, passes=8)
    return shaded, alpha


def build_tel_nelp_all() -> None:
    """Writes `tel_nelp.png` (`203tell`) and room-scoped `{room}__dan_nelp.png` (`204telc`/`220telf`/`221tela`)."""
    shaded, alpha = _render_atrium_lilypads(seed=630)
    save_tex("tel_nelp", shaded, alpha, max_rgb=194.0)
    for room in ("204telc", "220telf", "221tela"):
        save_tex(f"{room}__dan_nelp", shaded, alpha, max_rgb=194.0)


def build_tel_tr08() -> None:
    """Weathered burnt-copper/ochre horizontal ribbed Citadel atrium trim & planter-curb molding (copper twin of `tel_tr01`)."""
    s = 1024
    rgb, h = make_metal_canvas(s, (108, 58, 28), seed=608, vertical_brush=False, grain_amp=12.5, mottle_amp=18.0, warm_grime=0.20, scratches=200)
    for i in range(4):
        y0 = i * 0.25
        carve_rect_bevel(h, 0.0, y0 + 0.015, 1.0, y0 + 0.095, delta=0.12, bevel_px=5)
        mg = carve_rect_bevel(h, 0.0, y0 + 0.105, 1.0, y0 + 0.155, delta=-0.26, bevel_px=5)
        rgb -= mg[:, :, None] * 50.0
        carve_rect_bevel(h, 0.0, y0 + 0.165, 1.0, y0 + 0.220, delta=0.08, bevel_px=4)
        carve_hline(h, y0 + 0.235, width_px=6, depth=0.20)
        cx = 0.45 + (i % 2) * 0.06
        carve_rect_bevel(h, cx, y0 + 0.06, cx + 0.045, y0 + 0.17, delta=0.14, bevel_px=3)
    shaded, _, _ = height_shade(rgb, h, bump_strength=24.0, ao_strength=0.56, edge_wear=0.22, spec_strength=0.20, max_rgb=198.0, grime_drips=0.34, drip_seed=608)
    save_tex("tel_tr08", shaded, max_rgb=198.0)


def _build_tel_overhead_lights(name: str, tube_core: tuple[float, float, float], tube_edge: tuple[float, float, float], seed: int) -> None:
    """4-tube recessed Citadel overhead fluorescent light bank (`tel_hl1` ice-blue / `tel_lt03` crimson; strictly bloom-safe <= 202)."""
    s = 1024
    rgb, h = make_metal_canvas(s, (48, 52, 56), seed=seed, vertical_brush=False, grain_amp=11.5, mottle_amp=14.0, warm_grime=0.14, scratches=120)
    yy, xx = np.mgrid[0:s, 0:s].astype(np.float32) / s
    core = np.array(tube_core, dtype=np.float32)
    edge = np.array(tube_edge, dtype=np.float32)
    for i in range(4):
        yc = (i + 0.5) * 0.25
        # Recessed dark metal fixture channel
        carve_rect_bevel(h, 0.0, yc - 0.105, 1.0, yc + 0.105, delta=-0.16, bevel_px=5)
        # Glowing cylindrical diffuser tube (bloom-safe <= 202 so Telos corridors never blow out!)
        dy = np.abs(yy - yc) / 0.068
        in_tube = dy < 1.0
        prof = np.sqrt(np.clip(1.0 - dy * dy, 0.0, 1.0))
        rib = 0.94 + 0.06 * np.sin(xx * 2.0 * math.pi * 48.0)
        t_col = (edge[None, None, :] * (1.0 - prof[:, :, None]) + core[None, None, :] * prof[:, :, None]) * rib[:, :, None]
        # Soft spill glow onto fixture reflector walls
        spill = np.exp(-np.maximum(0.0, dy - 1.0) / 0.65) * (~in_tube) * (dy < 1.85)
        rgb = np.where(in_tube[:, :, None], t_col, rgb + spill[:, :, None] * edge[None, None, :] * 0.28)
        h = np.where(in_tube, 0.54 + prof * 0.14, h)
        # Central machined dark-alloy ballast clamp bracket (`x=0.455..0.545`)
        mc = carve_rect_bevel(h, 0.458, yc - 0.095, 0.542, yc + 0.095, delta=0.18, bevel_px=4)
        rgb = rgb * (1.0 - mc[:, :, None]) + np.array([34, 38, 42], dtype=np.float32) * mc[:, :, None]
        carve_bolt(h, rgb, 0.500, yc, r_px=7.0, recessed=True)
    shaded, _, _ = height_shade(rgb, h.astype(np.float32), bump_strength=18.0, ao_strength=0.42, edge_wear=0.14, spec_strength=0.16, max_rgb=202.0)
    save_tex(name, shaded, max_rgb=202.0)


def build_tel_hl1() -> None:
    _build_tel_overhead_lights("tel_hl1", (184, 198, 202), (82, 138, 174), seed=641)


def build_tel_lt03() -> None:
    _build_tel_overhead_lights("tel_lt03", (202, 146, 132), (168, 36, 26), seed=643)


# ============================================================================
# 6C. TELOS CANTINA (`207tel`) BAR BOTTLES, COUNTERS, SHELVES, PAZAAK & LIGHTS
# ============================================================================

def build_tel_bars() -> None:
    """1024x1024 glossy Corellian/Hutt-Space liquor bottle, glassware & Aurebesh label atlas (`CM_baremetal`, 2,488 faces in `207tel_1`)."""
    s = 1024
    rgb = np.full((s, s, 3), 10.0, dtype=np.float32)
    h = np.full((s, s), 0.50, dtype=np.float32)
    alpha = np.full((s, s), 245.0, dtype=np.float32)  # matte in void/labels, glossy (126..165) on bottle glass!
    yy, xx = np.mgrid[0:s, 0:s].astype(np.float32) / s
    glass_mottle = periodic_noise(s, 701, 4.0, 36.0, 1.50) - 0.5
    fine_grain = periodic_noise(s, 702, 40.0, 260.0, 1.05) - 0.5

    def _paint_glass_panel(
        x0: int, y0: int, x1: int, y1: int,
        base_col: tuple[float, float, float],
        hi_col: tuple[float, float, float],
        glass_alpha: float = 138.0,
        neck_band: tuple[int, int, tuple[float, float, float]] | None = None,
        label_box: tuple[int, int, int, int, tuple[float, float, float], tuple[float, float, float], str] | None = None,
    ) -> None:
        bw, bh = x1 - x0, y1 - y0
        ux = np.linspace(0.0, 1.0, bw, dtype=np.float32)[None, :]
        uy = np.linspace(0.0, 1.0, bh, dtype=np.float32)[:, None]
        # Subtle cylindrical glass specular highlight + rich deep edge-wall absorption
        cyl = np.exp(-((ux - 0.36) / 0.28) ** 2) * 0.75 + np.exp(-((ux - 0.78) / 0.14) ** 2) * 0.35
        vert_grad = 0.78 + 0.32 * np.sin(uy * math.pi)
        bc = np.array(base_col, dtype=np.float32)[None, None, :]
        hc = np.array(hi_col, dtype=np.float32)[None, None, :]
        m = glass_mottle[y0:y1, x0:x1, None] * 12.0 + fine_grain[y0:y1, x0:x1, None] * 5.0
        col = (bc * (1.0 - cyl[:, :, None] * 0.45) + hc * (cyl[:, :, None] * 0.45)) * vert_grad[:, :, None] + m
        rgb[y0:y1, x0:x1] = np.clip(col, 0.0, 195.0)
        alpha[y0:y1, x0:x1] = np.clip(glass_alpha - cyl * 22.0, 112.0, 185.0)
        h[y0:y1, x0:x1] = 0.52 + cyl * 0.08 + glass_mottle[y0:y1, x0:x1] * 0.02
        # Optional metallic foil bottle-neck wrap
        if neck_band is not None:
            ny0, ny1, ncol = neck_band
            nc = np.array(ncol, dtype=np.float32)[None, None, :]
            n_rib = 0.88 + 0.16 * np.sin(np.linspace(0, 6.0 * math.pi, ny1 - ny0, dtype=np.float32))[:, None, None]
            rgb[ny0:ny1, x0:x1] = np.clip(nc * n_rib + m[: ny1 - ny0], 0.0, 195.0)
            alpha[ny0:ny1, x0:x1] = 158.0  # brushed metallic foil collar!
            h[ny0:ny1, x0:x1] += 0.04
        # Optional matte antique paper Aurebesh bottle label with metallic border
        if label_box is not None:
            lx0, ly0, lx1, ly1, lbg, lfg, ltxt = label_box
            im_l = Image.fromarray(np.clip(rgb[ly0:ly1, lx0:lx1], 0, 195).astype(np.uint8))
            dr = ImageDraw.Draw(im_l)
            lw, lh = lx1 - lx0, ly1 - ly0
            dr.rectangle([2, 2, lw - 3, lh - 3], fill=tuple(int(c) for c in lbg), outline=tuple(int(c) for c in lfg), width=3)
            dr.rectangle([8, 8, lw - 9, lh - 9], outline=tuple(int(c * 0.82) for c in lfg), width=2)
            l_arr = np.asarray(im_l, dtype=np.float32) + fine_grain[ly0:ly1, lx0:lx1, None] * 9.0
            rgb[ly0:ly1, lx0:lx1] = np.clip(l_arr, 0.0, 195.0)
            stamp_aurebesh(rgb, ltxt, (lx0 + 14, ly0 + 14, lx1 - 14, ly1 - 14), tuple(int(c) for c in lfg), glow=0.0, stroke=0.095)
            alpha[ly0:ly1, lx0:lx1] = 248.0  # matte tactile parchment label
            h[ly0:ly1, lx0:lx1] += 0.03

    # 1. Top row (`y=0..256`): brushed pewter bottle caps, tumbler rims & smoked bronze wax-sealed necks (1:1 vanilla)
    cap_rgb, cap_h = make_metal_canvas(s, (68, 72, 70), seed=703, vertical_brush=False, grain_amp=10.0, mottle_amp=12.0, scratches=80)
    rgb[0:192, 0:512] = cap_rgb[0:192, 0:512]
    h[0:192, 0:512] = cap_h[0:192, 0:512]
    alpha[0:192, 0:512] = 162.0
    # Subtle circular cap & tumbler base rings in top-left (`y=0..160, x=0..512`)
    for cx_f in (0.09, 0.25, 0.41):
        d = np.sqrt((xx - cx_f) ** 2 + (yy - 0.075) ** 2)
        ring = np.exp(-((d - 0.052) / 0.008) ** 2)
        h += ring * 0.12
        rgb += ring[:, :, None] * 24.0
    # Top-right dark brass/crimson foil neck caps (`x=512..1024, y=0..256`)
    _paint_glass_panel(512, 0, 768, 240, (56, 36, 34), (92, 56, 48), glass_alpha=172.0)
    _paint_glass_panel(768, 0, 1024, 240, (58, 50, 32), (96, 82, 48), glass_alpha=182.0)

    # 2. Mid-left Corellian aged-burgundy brandy bottle (`x=0..320, y=256..608`)
    _paint_glass_panel(
        0, 256, 320, 608,
        base_col=(48, 20, 18), hi_col=(86, 36, 28), glass_alpha=136.0,
        neck_band=(256, 336, (88, 72, 48)),
        label_box=(16, 404, 304, 520, (56, 24, 24), (178, 152, 108), "CORELLIAN"),
    )

    # 3. Mid-narrow etched crystal tumbler glass panel (`x=320..476, y=256..512`)
    _paint_glass_panel(320, 256, 476, 512, base_col=(72, 78, 78), hi_col=(128, 138, 136), glass_alpha=128.0)
    # Crisp vertical fluted crystal tumbler grooves
    flute = np.sin(xx[256:512, 320:476] * 2.0 * math.pi * 42.0)
    h[256:512, 320:476] += flute * 0.05
    rgb[256:512, 320:476] += flute[:, :, None] * 10.0

    # 4. Mid-center sapphire-cobalt Citadel Lum bottle (`x=476..768, y=240..560`)
    _paint_glass_panel(
        476, 240, 768, 560,
        base_col=(36, 52, 76), hi_col=(68, 96, 134), glass_alpha=132.0,
        label_box=(492, 376, 752, 456, (112, 104, 56), (40, 32, 18), "CITADEL"),
    )

    # 5. Mid-right forest-emerald Tarisian Ale bottle (`x=768..1024, y=240..560`)
    _paint_glass_panel(
        768, 240, 1024, 560,
        base_col=(36, 54, 28), hi_col=(66, 92, 44), glass_alpha=134.0,
        label_box=(784, 376, 1008, 456, (38, 58, 32), (186, 174, 118), "TARIS ALE"),
    )

    # 6. Bottom-left antique olive Telos Spice brew bottle (`x=0..320, y=608..1024`)
    _paint_glass_panel(
        0, 608, 320, 1024,
        base_col=(34, 48, 24), hi_col=(66, 86, 38), glass_alpha=134.0,
        neck_band=(608, 728, (92, 76, 40)),
        label_box=(16, 836, 304, 946, (32, 46, 24), (182, 162, 86), "TELOS ALE"),
    )

    # 7. Bottom-center smoked plum Hutt-Space brandy bottle (`x=476..768, y=560..1024`)
    _paint_glass_panel(
        476, 560, 768, 1024,
        base_col=(56, 30, 52), hi_col=(96, 50, 84), glass_alpha=130.0,
        neck_band=(560, 672, (94, 78, 48)),
        label_box=(492, 836, 752, 956, (68, 26, 38), (184, 152, 102), "HUTT RUM"),
    )

    # 8. Bottom-right deep crimson Iziz Vintage bottle (`x=768..1024, y=560..1024`)
    _paint_glass_panel(
        768, 560, 1024, 1024,
        base_col=(68, 24, 22), hi_col=(114, 42, 34), glass_alpha=130.0,
        neck_band=(560, 672, (86, 44, 34)),
        label_box=(784, 836, 1008, 956, (94, 72, 44), (36, 18, 16), "IZIZ WINE"),
    )

    shaded, ao, _ = height_shade(rgb, h, bump_strength=16.0, ao_strength=0.34, edge_wear=0.10, spec_strength=0.22, max_rgb=195.0)
    a_out = np.clip(alpha + (1.0 - ao) * 28.0, 104.0, 255.0).astype(np.uint8)
    save_tex("tel_bars", shaded, a_out, max_rgb=195.0)


def build_plc_pazaak() -> None:
    """1024x1024 tactile Pazaak card stack (edge pile, ornate Republic card back, Green Main, Red `-` & Blue `+` cards)."""
    s = 1024
    rgb = np.full((s, s, 3), 24.0, dtype=np.float32)
    h = np.full((s, s), 0.50, dtype=np.float32)
    yy, xx = np.mgrid[0:s, 0:s].astype(np.float32) / s
    paper_n = periodic_noise(s, 710, 28.0, 280.0, 1.05) - 0.5

    # 1. Left stacked cardstock edge strip (`x=0..248`) — 18 crisp layered Pazaak card edges w/ subtle metallic wear
    in_stack = xx < 0.242
    edge_phase = np.sin(xx * 2.0 * math.pi * 76.0)
    stack_col = np.array([122.0, 108.0, 92.0], dtype=np.float32)[None, None, :] * (0.45 + 0.55 * (0.5 + 0.5 * edge_phase))[:, :, None]
    rgb = np.where(in_stack[:, :, None], stack_col + paper_n[:, :, None] * 14.0, rgb)
    h = np.where(in_stack, 0.50 + edge_phase * 0.08, h)

    # Helper to draw a crisp beveled Pazaak card face inside exact vanilla UV quadrant
    def _draw_card(x0: int, y0: int, x1: int, y1: int, frame_col: tuple[int, int, int], badge: str | None) -> None:
        bw, bh = x1 - x0, y1 - y0
        # Warm parchment outer card border (`10px` margin matching vanilla)
        rgb[y0:y1, x0:x1] = np.array([154.0, 134.0, 114.0], dtype=np.float32) + paper_n[y0:y1, x0:x1, None] * 12.0
        carve_rect_bevel(h, x0 / s, y0 / s, x1 / s, y1 / s, delta=0.06, bevel_px=6)
        im_c = Image.fromarray(np.clip(rgb[y0:y1, x0:x1], 0, 198).astype(np.uint8))
        dr = ImageDraw.Draw(im_c)
        m = 22
        # Main colored card face panel
        dr.rounded_rectangle([m, m, bw - m, bh - m], radius=24, fill=frame_col, outline=(28, 26, 24), width=5)
        # Inner stepped metallic trim line
        dr.rounded_rectangle([m + 14, m + 14, bw - m - 14, bh - m - 14], radius=16, outline=(188, 178, 162), width=3)
        if badge == "back":
            # Ornate metallic bronze-pewter Republic/Pazaak hexagon diamond emblem on card back
            cx, cy = bw // 2, int(bh * 0.44)
            dr.rounded_rectangle([m + 28, m + 36, bw - m - 28, int(bh * 0.72)], radius=18, fill=(84, 76, 68), outline=(146, 134, 118), width=4)
            star = [
                (cx, cy - 82), (cx + 42, cy - 42), (cx + 92, cy - 42), (cx + 62, cy),
                (cx + 92, cy + 42), (cx + 42, cy + 42), (cx, cy + 82),
                (cx - 42, cy + 42), (cx - 92, cy + 42), (cx - 62, cy),
                (cx - 92, cy - 42), (cx - 42, cy - 42),
            ]
            dr.polygon(star, fill=(138, 126, 110), outline=(42, 38, 34), width=4)
            # Lower circular medallion notch & brass corner rivet matching vanilla top-left card back
            dr.ellipse([cx - 48, int(bh * 0.78), cx + 48, int(bh * 0.96)], fill=(118, 106, 94), outline=(44, 40, 36), width=4)
            dr.ellipse([bw - m - 42, m + 10, bw - m - 10, m + 42], fill=(162, 146, 122), outline=(36, 32, 28), width=3)
        else:
            # Recessed glossy dark LCD value window (`y=0.28..0.60`) + lower metallic bar
            dr.rounded_rectangle([m + 28, int(bh * 0.28), bw - m - 28, int(bh * 0.58)], radius=12, fill=(14, 16, 18), outline=(182, 174, 160), width=5)
            dr.rectangle([m + 42, int(bh * 0.33), bw - m - 42, int(bh * 0.53)], fill=(10, 12, 14), outline=(64, 72, 76), width=2)
            # Lower decorative Pazaak card foil accent band
            dr.rounded_rectangle([m + 38, int(bh * 0.68), bw - m - 38, int(bh * 0.82)], radius=10, fill=(28, 32, 36), outline=(168, 158, 142), width=3)
            # Top-right circular polarity badge (`+` / `-`)
            if badge in ("+", "-"):
                bx, by, br = bw - m - 36, m + 36, 34
                dr.ellipse([bx - br, by - br, bx + br, by + br], fill=(194, 190, 184), outline=(28, 26, 26), width=4)
                dr.ellipse([bx - br + 7, by - br + 7, bx + br - 7, by + br - 7], fill=frame_col)
                dr.rectangle([bx - 16, by - 5, bx + 16, by + 5], fill=(196, 194, 190))
                if badge == "+":
                    dr.rectangle([bx - 5, by - 16, bx + 5, by + 16], fill=(196, 194, 190))
        rgb[y0:y1, x0:x1] = np.asarray(im_c, dtype=np.float32) + paper_n[y0:y1, x0:x1, None] * 8.0

    # Exact 1:1 vanilla quadrants: card back top-mid, Green top-right, Red `-` bottom-mid, Blue `+` bottom-right
    _draw_card(256, 0, 638, 508, (112, 100, 88), "back")
    _draw_card(642, 0, 1024, 508, (34, 148, 44), "green")
    _draw_card(256, 516, 638, 1024, (158, 34, 30), "-")
    _draw_card(642, 516, 1024, 1024, (34, 68, 158), "+")

    shaded, _, _ = height_shade(rgb, h, bump_strength=16.0, ao_strength=0.38, edge_wear=0.14, spec_strength=0.14, max_rgb=198.0)
    save_tex("plc_pazaak", shaded, max_rgb=198.0)


def build_207tel_nar_bar1() -> None:
    """Room-scoped `207tel_1__nar_bar1.png` — heavy brushed smoky gunmetal cantina bar counter & wrap paneling."""
    s = 1024
    rgb, h = make_metal_canvas(s, (62, 62, 60), seed=721, vertical_brush=False, grain_amp=13.5, mottle_amp=18.0, warm_grime=0.26, scratches=240)
    # Exact 1:1 structural bar counter seams (`y=0.06, 0.72; x=0.47, 0.99`)
    carve_hline(h, 0.062, width_px=7, depth=0.24)
    carve_hline(h, 0.725, width_px=8, depth=0.26)
    carve_vline(h, 0.475, width_px=7, depth=0.24, y0_f=0.062, y1_f=0.725)
    carve_vline(h, 0.062, width_px=6, depth=0.22, y0_f=0.062, y1_f=0.725)
    # Recessed square vertical-slat bar counter service grille upper-left (`x=0.14..0.41, y=0.12..0.46`)
    mg = carve_rect_bevel(h, 0.14, 0.12, 0.41, 0.46, delta=-0.24, bevel_px=9)
    rgb -= mg[:, :, None] * 26.0
    yy, xx = np.mgrid[0:s, 0:s].astype(np.float32) / s
    in_g = (xx >= 0.165) & (xx <= 0.385) & (yy >= 0.15) & (yy <= 0.43)
    slat = ((xx - 0.165) / 0.22) * 8.0
    frac = slat - np.floor(slat)
    h = np.where(in_g, h + np.where(frac < 0.62, 0.08, -0.09), h)
    rgb = np.where(in_g[:, :, None], np.where(frac[:, :, None] < 0.62, 68.0, 20.0), rgb)
    # Corner tie-down bolts & counter bar-wear ring scuffs
    for (bx, by) in ((0.10, 0.11), (0.44, 0.11), (0.10, 0.68), (0.44, 0.68), (0.52, 0.11), (0.94, 0.11), (0.52, 0.68), (0.94, 0.68)):
        carve_bolt(h, rgb, bx, by, r_px=5.5, recessed=True)
    shaded, _, _ = height_shade(rgb, h, bump_strength=24.0, ao_strength=0.58, edge_wear=0.22, spec_strength=0.18, max_rgb=190.0, grime_drips=0.40, drip_seed=721)
    save_tex("207tel_1__nar_bar1", shaded, max_rgb=190.0)


def build_207tel_nar_bar2() -> None:
    """Room-scoped `207tel_1__nar_bar2.png` — weathered warm bronze-slate cantina tap deck & dispenser housings."""
    s = 1024
    rgb, h = make_metal_canvas(s, (60, 56, 46), seed=722, vertical_brush=True, grain_amp=13.5, mottle_amp=19.0, warm_grime=0.30, scratches=220)
    # Vertical bar-trim channel & border seams (`x=0.77, 0.03`)
    carve_vline(h, 0.032, width_px=6, depth=0.22)
    carve_vline(h, 0.775, width_px=8, depth=0.26)
    carve_hline(h, 0.025, width_px=6, depth=0.20)
    carve_hline(h, 0.965, width_px=6, depth=0.20)
    # Twin recessed brass/steel beverage dispenser & valve control boxes joined by horizontal conduit rib (1:1 vanilla)
    carve_rect_bevel(h, 0.42, 0.435, 0.56, 0.485, delta=0.12, bevel_px=4)
    carve_hline(h, 0.460, width_px=3, depth=0.10, x0_f=0.42, x1_f=0.56)
    yy, xx = np.mgrid[0:s, 0:s].astype(np.float32) / s
    # Left square dispenser access box (`x=0.18..0.44, y=0.24..0.58`)
    ml = carve_rect_bevel(h, 0.18, 0.24, 0.44, 0.58, delta=-0.22, bevel_px=9)
    rgb -= ml[:, :, None] * 24.0
    in_l = (xx >= 0.21) & (xx <= 0.41) & (yy >= 0.28) & (yy <= 0.54)
    gl = ((yy - 0.28) / 0.26) * 7.0
    fl = gl - np.floor(gl)
    rgb = np.where(in_l[:, :, None], np.where(fl[:, :, None] < 0.60, 62.0, 18.0), rgb)
    h = np.where(in_l, h + np.where(fl < 0.60, 0.06, -0.08), h)
    # Right horizontal pressurized tap vent box (`x=0.54..0.77, y=0.35..0.56`)
    mr = carve_rect_bevel(h, 0.54, 0.35, 0.77, 0.56, delta=-0.22, bevel_px=8)
    rgb -= mr[:, :, None] * 24.0
    in_r = (xx >= 0.57) & (xx <= 0.74) & (yy >= 0.38) & (yy <= 0.53)
    gr = ((yy - 0.38) / 0.15) * 6.0
    fr = gr - np.floor(gr)
    rgb = np.where(in_r[:, :, None], np.where(fr[:, :, None] < 0.58, 66.0, 18.0), rgb)
    h = np.where(in_r, h + np.where(fr < 0.58, 0.06, -0.08), h)
    # Rivet bolts along vertical bar frame
    for by in (0.10, 0.32, 0.68, 0.88):
        carve_bolt(h, rgb, 0.745, by, r_px=5.5, recessed=True)
    shaded, _, _ = height_shade(rgb, h, bump_strength=24.0, ao_strength=0.58, edge_wear=0.22, spec_strength=0.18, max_rgb=190.0, grime_drips=0.42, drip_seed=722)
    save_tex("207tel_1__nar_bar2", shaded, max_rgb=190.0)


def build_207tel_nar_bar3() -> None:
    """Room-scoped `207tel_1__nar_bar3.png` — dark oiled bronze-gunmetal recessed cantina barback shelving & bottle-rack grid."""
    s = 1024
    rgb, h = make_metal_canvas(s, (52, 50, 38), seed=723, vertical_brush=False, grain_amp=12.5, mottle_amp=17.0, warm_grime=0.30, scratches=180)
    # 8 columns x 14 rows of deeply recessed barback bottle cubby shelves (`y=0..0.82`) + lower brushed plinth (`0.82..1.0`)
    n_cols, n_rows = 8, 14
    for r in range(n_rows):
        y0 = 0.01 + r * (0.80 / n_rows)
        y1 = y0 + (0.80 / n_rows) - 0.014
        for c in range(n_cols):
            x0 = 0.01 + c * (0.98 / n_cols)
            x1 = x0 + (0.98 / n_cols) - 0.018
            mc = carve_rect_bevel(h, x0, y0, x1, y1, delta=-0.20, bevel_px=4)
            rgb -= mc[:, :, None] * 24.0
    # Lower horizontal bar-plinth transition rail (`y=0.82`)
    carve_hline(h, 0.820, width_px=8, depth=0.26)
    carve_hline(h, 0.960, width_px=6, depth=0.20)
    for xf in (0.25, 0.50, 0.75):
        carve_vline(h, xf, width_px=5, depth=0.16, y0_f=0.82, y1_f=1.0)
    shaded, _, _ = height_shade(rgb, h, bump_strength=24.0, ao_strength=0.60, edge_wear=0.20, spec_strength=0.16, max_rgb=185.0, grime_drips=0.40, drip_seed=723)
    save_tex("207tel_1__nar_bar3", shaded, max_rgb=185.0)


def build_207tel_nar_met1() -> None:
    """Room-scoped `207tel_1__nar_met1.png` — dark smoky charcoal-steel 4-bay louvered cantina barback exhaust wall (`CM_baremetal`)."""
    s = 1024
    rgb, h = make_metal_canvas(s, (66, 66, 66), seed=724, vertical_brush=True, grain_amp=13.0, mottle_amp=18.0, warm_grime=0.34, scratches=220)
    matte = np.zeros((s, s), dtype=np.float32)
    for xf in (0.04, 0.25, 0.50, 0.75, 0.96):
        carve_vline(h, xf, width_px=6, depth=0.20, y0_f=0.0, y1_f=0.295)
        carve_vline(h, xf, width_px=6, depth=0.20, y0_f=0.665, y1_f=1.0)
    carve_rect_bevel(h, 0.0, 0.285, 1.0, 0.312, delta=0.12, bevel_px=4)
    carve_rect_bevel(h, 0.0, 0.648, 1.0, 0.675, delta=0.12, bevel_px=4)
    cav = carve_rect_bevel(h, 0.0, 0.312, 1.0, 0.648, delta=-0.28, bevel_px=8)
    matte = np.maximum(matte, cav * 0.78)
    yy, xx = np.mgrid[0:s, 0:s].astype(np.float32) / s
    for i in range(4):
        bx0 = 0.018 + i * 0.246
        bx1 = bx0 + 0.224
        in_bay = (xx >= bx0) & (xx <= bx1) & (yy >= 0.316) & (yy <= 0.644)
        slat_phase = ((yy - 0.316) / (0.644 - 0.316)) * 14.0
        frac = slat_phase - np.floor(slat_phase)
        slat_h = np.where(frac < 0.72, 0.09 * (1.0 - frac / 0.72), -0.10)
        slat_luma = np.where(frac < 0.72, 134.0 - 52.0 * (frac / 0.72), 18.0)
        bx_rel = np.clip((xx - bx0) / max(1e-4, bx1 - bx0), 0.0, 1.0)
        edge_ao = 0.56 + 0.44 * np.maximum(0.0, np.sin(bx_rel * math.pi)) ** 0.35
        h = np.where(in_bay, h + slat_h, h)
        rgb = np.where(in_bay[:, :, None], (slat_luma * edge_ao)[:, :, None], rgb)
    for mx in (0.0, 0.246, 0.492, 0.738, 0.984):
        carve_rect_bevel(h, mx, 0.305, min(1.0, mx + 0.020), 0.655, delta=0.14, bevel_px=4)
    shaded, ao, _ = height_shade(rgb, h, bump_strength=24.0, ao_strength=0.58, edge_wear=0.22, spec_strength=0.18, max_rgb=194.0, grime_drips=0.46, drip_seed=724)
    a = envmap_alpha(ao, h, base_alpha=236.0, matte_mask=matte, seed=724)
    save_tex("207tel_1__nar_met1", shaded, a, max_rgb=194.0)


def build_tel_lt02() -> None:
    """4 horizontal fluted glass prism Cantina accent light strips (amber, dual ice-cyan, crimson; strictly bloom-safe <= 198!)."""
    s = 1024
    rgb, h = make_metal_canvas(s, (26, 28, 30), seed=732, vertical_brush=False, grain_amp=10.0, mottle_amp=10.0, scratches=80)
    yy, xx = np.mgrid[0:s, 0:s].astype(np.float32) / s
    # Exact 1:1 vanilla 4 rows: warm amber-gold, cyan, cyan, deep crimson
    strips = [
        (0.125, (198, 166, 72), (146, 86, 18)),
        (0.375, (164, 198, 198), (28, 134, 164)),
        (0.625, (164, 198, 198), (28, 134, 164)),
        (0.875, (198, 92, 46), (154, 24, 16)),
    ]
    for yc, core_c, edge_c in strips:
        carve_rect_bevel(h, 0.0, yc - 0.105, 1.0, yc + 0.105, delta=-0.16, bevel_px=5)
        dy = np.abs(yy - yc) / 0.088
        in_strip = dy < 1.0
        # Soft center-lit diffuser hot-core + vertical frosted glass prism ribs (matching vanilla 1:1!)
        prof_y = np.clip(1.0 - dy * dy, 0.0, 1.0)
        prof_x = 0.62 + 0.38 * np.exp(-((xx - 0.50) / 0.34) ** 2)
        flute = 0.80 + 0.20 * np.cos(xx * 2.0 * math.pi * 64.0)
        # Fine dark machined lens clamp joints every quarter
        clamp = np.exp(-((np.minimum((xx * 4.0) % 1.0, 1.0 - ((xx * 4.0) % 1.0))) / 0.025) ** 2)
        core = np.array(core_c, dtype=np.float32)[None, None, :]
        edge = np.array(edge_c, dtype=np.float32)[None, None, :]
        glow_w = np.clip(prof_y * prof_x, 0.0, 1.0)
        col = (edge * (1.0 - glow_w[:, :, None]) + core * glow_w[:, :, None]) * flute[:, :, None] * (1.0 - clamp[:, :, None] * 0.55)
        rgb = np.where(in_strip[:, :, None], col, rgb)
        h = np.where(in_strip, 0.52 + prof_y * 0.12 + flute * 0.04, h)
    shaded, _, _ = height_shade(rgb, h.astype(np.float32), bump_strength=16.0, ao_strength=0.38, edge_wear=0.10, spec_strength=0.14, max_rgb=198.0)
    save_tex("tel_lt02", shaded, max_rgb=198.0)


def build_tel_hl5() -> None:
    """Circular punchthrough frosted cyan-white ribbed Cantina ceiling dome luminaire (`blending punchthrough`, at=0.45, max RGB <= 196)."""
    s = 1024
    rgb, h = make_metal_canvas(s, (66, 76, 80), seed=735, vertical_brush=True, grain_amp=10.0, mottle_amp=10.0, scratches=80)
    yy, xx = np.mgrid[0:s, 0:s].astype(np.float32) / s
    dx, dy = xx - 0.5, yy - 0.5
    r = np.sqrt(dx * dx + dy * dy)
    # Circular outer metallic bezel (`r <= 0.468`) with punchthrough cutout outside
    in_disc = r <= 0.468
    ring = np.clip(1.0 - np.abs(r - 0.425) / 0.042, 0.0, 1.0)
    h += ring * 0.18
    rgb = rgb * (1.0 - ring[:, :, None] * 0.45) + np.array([106, 120, 126], dtype=np.float32) * (ring[:, :, None] * 0.45)
    # Frosted cyan-white vertical-ribbed diffuser lens (`r < 0.392`, bloom-safe <= 196!)
    in_lens = r < 0.392
    radial = np.clip(1.0 - (r / 0.392) ** 1.65, 0.0, 1.0)
    rib = 0.84 + 0.16 * np.cos(xx * 2.0 * math.pi * 24.0)
    lens_col = np.empty((s, s, 3), dtype=np.float32)
    lens_col[:, :, 0] = (86.0 + 70.0 * radial) * rib
    lens_col[:, :, 1] = (138.0 + 54.0 * radial) * rib
    lens_col[:, :, 2] = (146.0 + 48.0 * radial) * rib
    rgb = np.where(in_lens[:, :, None], lens_col, rgb)
    h = np.where(in_lens, 0.52 + radial * 0.12 + rib * 0.02, h)
    shaded, _, _ = height_shade(rgb, h.astype(np.float32), bump_strength=16.0, ao_strength=0.34, edge_wear=0.14, spec_strength=0.16, max_rgb=196.0)
    alpha = np.where(in_disc, 255, 0).astype(np.uint8)
    shaded = _dilate_cutout_rgb(shaded, alpha, passes=6)
    save_tex("tel_hl5", shaded, alpha, max_rgb=196.0)


def build_tel_ja22() -> None:
    """Tactile honed dark charcoal-indigo Cantina architectural slate (`207tel_1`, mean ~[71,72,85])."""
    s = 1024
    rgb, h = make_jedi_marble_canvas(s, (70, 72, 84), seed=742, vein_strength=11.0, frost_amt=0.06)
    shaded, _, _ = height_shade(rgb, h, bump_strength=20.0, ao_strength=0.46, edge_wear=0.12, spec_strength=0.12, max_rgb=185.0)
    save_tex("tel_ja22", shaded, max_rgb=185.0)


def build_tel_nwn3() -> None:
    """Deep dark smoked glossy Cantina viewport/bar glass (`CM_baremetal`, max RGB <= 175)."""
    s = 1024
    yy, xx = np.mgrid[0:s, 0:s].astype(np.float32) / s
    n = periodic_noise(s, 743, 6.0, 64.0, 1.45) - 0.5
    rgb = np.empty((s, s, 3), dtype=np.float32)
    # Subtle soft floor/sill reflection glow near top/bottom bezels matching vanilla `tel_nwn3`
    edge_glow = np.exp(-((yy - 0.94) / 0.06) ** 2) * 0.85 + np.exp(-((yy - 0.04) / 0.05) ** 2) * 0.55
    rgb[:, :, 0] = 10.0 + edge_glow * 24.0 + n * 6.0
    rgb[:, :, 1] = 14.0 + edge_glow * 30.0 + n * 7.0
    rgb[:, :, 2] = 18.0 + edge_glow * 34.0 + n * 8.0
    # Crisp dark brushed mullion lip top & bottom
    h = np.full((s, s), 0.50, dtype=np.float32) + n * 0.012
    carve_hline(h, 0.02, width_px=5, depth=0.14)
    carve_hline(h, 0.98, width_px=5, depth=0.14)
    shaded, _, _ = height_shade(rgb, h, bump_strength=12.0, ao_strength=0.28, edge_wear=0.10, spec_strength=0.16, max_rgb=175.0)
    # Glossy smoked glass envmap reflection (`alpha = 165..228`)
    a = np.clip(178.0 + n * 24.0 + edge_glow * 26.0, 152.0, 236.0).astype(np.uint8)
    save_tex("tel_nwn3", shaded, a, max_rgb=175.0)


def build_tel_ht1() -> None:
    """Modular asymmetric brushed gunmetal Cantina corridor plate (`207tel_2`)."""
    s = 1024
    rgb, h = make_metal_canvas(s, (96, 98, 92), seed=745, vertical_brush=True, grain_amp=12.5, mottle_amp=16.0, warm_grime=0.18, scratches=190)
    carve_hline(h, 0.035, width_px=6, depth=0.20)
    carve_hline(h, 0.340, width_px=6, depth=0.20)
    carve_hline(h, 0.720, width_px=6, depth=0.20)
    carve_vline(h, 0.520, width_px=6, depth=0.20, y0_f=0.035, y1_f=0.340)
    carve_vline(h, 0.140, width_px=6, depth=0.20, y0_f=0.340, y1_f=0.720)
    carve_vline(h, 0.700, width_px=6, depth=0.20, y0_f=0.640, y1_f=1.000)
    carve_vline(h, 0.960, width_px=5, depth=0.18)
    shaded, _, _ = height_shade(rgb, h, bump_strength=23.0, ao_strength=0.54, edge_wear=0.20, spec_strength=0.16, max_rgb=195.0, grime_drips=0.34, drip_seed=745)
    save_tex("tel_ht1", shaded, max_rgb=195.0)


# ============================================================================
# 7. REGISTRY & PARALLEL BUILD DRIVER
# ============================================================================

BUILDERS: dict[str, Callable[[], None]] = {
    # Citadel Station Walls (17)
    "tel_wl06": build_tel_wl06,
    "tel_wl03": build_tel_wl03,
    "tel_wl07": build_tel_wl07,
    "tel_wl11": build_tel_wl11,
    "tel_hw1": build_tel_hw1,
    "tel_hw1_na": build_tel_hw1_na,
    "tel_hw8": build_tel_hw8,
    "tel_hw10": build_tel_hw10,
    "tel_hw3": build_tel_hw3,
    "tel_hw3_na": build_tel_hw3_na,
    "tel_hw2": build_tel_hw2,
    "tel_wl01": build_tel_wl01,
    "tel_hw7": build_tel_hw7,
    "tel_wl12": build_tel_wl12,
    "tel_hdf": build_tel_hdf,
    "tel_hw9": build_tel_hw9,
    "tel_dor14": build_tel_dor14,
    # Citadel Station Floors, Trims, Beams, Grates & Ceilings (23)
    "tel_tr07": build_tel_tr07,
    "tel_tr04": build_tel_tr04,
    "tel_tr02": build_tel_tr02,
    "tel_tr01": build_tel_tr01,
    "tel_tr08": build_tel_tr08,
    "tel_gr03": build_tel_gr03,
    "tel_hbms": build_tel_hbms,
    "tel_hbms3": build_tel_hbms3,
    "tel_hcl1": build_tel_hcl1,
    "tel_hcl2": build_tel_hcl2,
    "tel_hcl3": build_tel_hcl3,
    "tel_fl01": build_tel_fl01,
    "tel_fl02": build_tel_fl02,
    "tel_fl04": build_tel_fl04,
    "tel_fl05": build_tel_fl05,
    "tel_fl06": build_tel_fl06,
    "tel_fl08": build_tel_fl08,
    "tel_hf1": build_tel_hf1,
    "tel_hf2": build_tel_hf2,
    "tel_hf5": build_tel_hf5,
    "tel_hl1": build_tel_hl1,
    "tel_hl2": build_tel_hl2,
    "tel_lt03": build_tel_lt03,
    # Citadel Atrium Room-Scoped Turf, Flowers & Lily Pads (12 PNGs via 3 builders)
    "atrium_turf": build_tel_atrium_turf_scoped,
    "atrium_flwr": build_tel_flwr_all,
    "atrium_nelp": build_tel_nelp_all,
    # Telos Cantina (`207tel`) Bar Bottles, Counters, Shelving, Pazaak & Lighting (11)
    "tel_bars": build_tel_bars,
    "plc_pazaak": build_plc_pazaak,
    "207tel_1__nar_bar1": build_207tel_nar_bar1,
    "207tel_1__nar_bar2": build_207tel_nar_bar2,
    "207tel_1__nar_bar3": build_207tel_nar_bar3,
    "207tel_1__nar_met1": build_207tel_nar_met1,
    "tel_lt02": build_tel_lt02,
    "tel_hl5": build_tel_hl5,
    "tel_ja22": build_tel_ja22,
    "tel_nwn3": build_tel_nwn3,
    "tel_ht1": build_tel_ht1,
    # Citadel Station Signage, Billboards & Consoles (15)
    "tel_bbrds": build_tel_bbrds,
    "tel_bbrds3": build_tel_bbrds3,
    "tel_bbrds4": build_tel_bbrds4,
    "tel_hcmp": build_tel_hcmp,
    "tel_mon1": build_tel_mon1,
    "tel_mon2": build_tel_mon2,
    "tel_cp01": build_tel_cp01,
    "tel_hsn1": build_tel_hsn1,
    "tel_hsn2": build_tel_hsn2,
    "tel_hsn3": build_tel_hsn3,
    "tel_hsn4": build_tel_hsn4,
    "tel_hsn5": build_tel_hsn5,
    "tel_hsn6": build_tel_hsn6,
    "tel_hsn7": build_tel_hsn7,
    "tel_hsn8": build_tel_hsn8,
    # Restoration Zone & Military Base (12)
    "tel_rock02": build_tel_rock02,
    "tel_rock03": build_tel_rock03,
    "tel_rock07": build_tel_rock07,
    "tel_rock": build_tel_rock,
    "tel_grass": build_tel_grass,
    "tel_trunk01": build_tel_trunk01,
    "tel_wl04": build_tel_wl04,
    "tel_wl10": build_tel_wl10,
    "tel_wl09": build_tel_wl09,
    "tel_wl08": build_tel_wl08,
    "tel_tr05": build_tel_tr05,
    "tel_tr06": build_tel_tr06,
    # Polar Plateau & Secret Jedi Academy (20)
    "tel_ja05": build_tel_ja05,
    "tel_ja11": build_tel_ja11,
    "tel_ja16": build_tel_ja16,
    "tel_ja04": build_tel_ja04,
    "tel_ja08": build_tel_ja08,
    "tel_ja14": build_tel_ja14,
    "tel_ja01": build_tel_ja01,
    "tel_ja13": build_tel_ja13,
    "tel_ja20": build_tel_ja20,
    "tel_ja18": build_tel_ja18,
    "tel_ja03": build_tel_ja03,
    "tel_ja06": build_tel_ja06,
    "tel_ja02": build_tel_ja02,
    "tel_ja07": build_tel_ja07,
    "tel_ja12": build_tel_ja12,
    "tel_ja19": build_tel_ja19,
    "tel_fl09": build_tel_fl09,
    "tel_fl03": build_tel_fl03,
    "tel_snw": build_tel_snw,
    "tel_mont": build_tel_mont,
}


def main() -> int:
    parser = argparse.ArgumentParser(description="Build 82 clean-room 4x Telos IV override PNG textures.")
    parser.add_argument("--workers", type=int, default=6, help="Parallel thread workers (default 6)")
    parser.add_argument("--only", type=str, default="", help="Comma-separated substring filter (e.g. 'ja,snw')")
    args = parser.parse_args()

    filters = [f.strip().lower() for f in args.only.split(",") if f.strip()]
    targets = [
        (name, fn)
        for name, fn in BUILDERS.items()
        if not filters or any(flt in name for flt in filters)
    ]
    t0 = time.perf_counter()
    print(f"Generating {len(targets)} clean-room 4x Telos textures into {OUT_DIR} (workers={args.workers})...")

    def _run(item: tuple[str, Callable[[], None]]) -> str:
        name, fn = item
        fn()
        p = OUT_DIR / f"{name}.png"
        if p.is_file():
            return f"  {name:14s} ({p.stat().st_size // 1024:4d} KB)"
        return f"  {name:14s} (multi-room scoped)"

    with ThreadPoolExecutor(max_workers=max(1, args.workers)) as ex:
        for line in ex.map(_run, targets):
            print(line)

    dt = time.perf_counter() - t0
    print(f"Done: {len(targets)} Telos textures generated in {dt:.2f}s.")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
