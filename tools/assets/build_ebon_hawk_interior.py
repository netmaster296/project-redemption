#!/usr/bin/env python3
"""
Clean-Room Lore-Accurate 3951 BBY Ebon Hawk Interior Metals, Exposed Hydraulics/Wiring,
Cockpit Seats, Exterior Cockpit Hull & Light Fixtures Overhaul.

Generates 4x (1024x1024 / 512x512) tactile Corellian industrial starship textures into
`pack/textures/overrides/` with exact 1:1 vanilla UV alignment, authentic CM_Baremetal
metallic specular alpha masks, and crisp punchthrough alpha cutouts:
  - Bulkheads & Metals: leh_wall01, leh_blwall01, leh_blwall04, leh_blwall05,
    leh_brwall03 (exposed wires/hydraulics!), leh_grwall01, leh_floor05,
    ebo_ptch, ebo_ptch2, leh_greysmall, leh_pipe04, ebo_npip, ebo_npip2
  - Cockpit Seat Leather: ebo_npip3
  - Exterior Cockpit Hull / Mandibles: leh_ehawk02
  - Grates & Scaffolding (alpha cutout): leh_net01, ebo_scaf
  - Ship Light Fixtures: leh_light01..05
  - Crew Bunk Bedding: lmi_bed01

100% clean-room procedural generation using NumPy + Pillow (zero retail pixels copied).
"""
from __future__ import annotations

import argparse
import math
from pathlib import Path

import numpy as np
from PIL import Image, ImageDraw, ImageFilter


# ---------------------------------------------------------------------------
# Procedural Surface Physics Helpers (Tileable fBM, Brushed Steel, Height Shading)
# ---------------------------------------------------------------------------

def _tileable_fbm(h: int, w: int, seed: int = 1, octaves: int = 5, base_grid: int = 8) -> np.ndarray:
    """Fast tileable multi-octave value-noise fBM in [0, 1] of shape (h, w)."""
    rng = np.random.default_rng(seed)
    acc = np.zeros((h, w), dtype=np.float32)
    amp = 1.0
    norm = 0.0
    for o in range(octaves):
        gh = min(h, max(2, base_grid * (1 << o)))
        gw = min(w, max(2, base_grid * (1 << o)))
        grid = rng.random((gh, gw), dtype=np.float32)
        # Periodic bilinear interpolation for seamless tiling
        yy = np.linspace(0.0, gh, h, endpoint=False, dtype=np.float32)
        xx = np.linspace(0.0, gw, w, endpoint=False, dtype=np.float32)
        y0 = np.floor(yy).astype(np.int32) % gh
        x0 = np.floor(xx).astype(np.int32) % gw
        y1 = (y0 + 1) % gh
        x1 = (x0 + 1) % gw
        fy = (yy - np.floor(yy))[:, None]
        fx = (xx - np.floor(xx))[None, :]
        fy = fy * fy * (3.0 - 2.0 * fy)
        fx = fx * fx * (3.0 - 2.0 * fx)
        v00 = grid[y0[:, None], x0[None, :]]
        v10 = grid[y0[:, None], x1[None, :]]
        v01 = grid[y1[:, None], x0[None, :]]
        v11 = grid[y1[:, None], x1[None, :]]
        interp = (v00 * (1.0 - fx) + v10 * fx) * (1.0 - fy) + (v01 * (1.0 - fx) + v11 * fx) * fy
        acc += interp * amp
        norm += amp
        amp *= 0.52
    return np.clip(acc / max(norm, 1e-6), 0.0, 1.0)


def _brushed_metal_field(
    h: int,
    w: int,
    seed: int = 10,
    horizontal: bool = True,
    scratch_count: int = 240,
) -> tuple[np.ndarray, np.ndarray, np.ndarray]:
    """
    Returns `(patina, brush, scratches)` all float32 [0..1] of shape (h, w):
    - `patina`: rolled durasteel mill-scale variation
    - `brush`: fine anisotropic brushed metal grain
    - `scratches`: crisp hairline metal scratches & edge scuffs
    """
    patina = _tileable_fbm(h, w, seed=seed, octaves=5, base_grid=8)
    rng = np.random.default_rng(seed + 101)
    # Fine anisotropic brushed grain (stretched 12x along brush axis)
    if horizontal:
        raw_b = rng.normal(0.5, 0.22, size=(h, max(8, w // 12))).astype(np.float32)
    else:
        raw_b = rng.normal(0.5, 0.22, size=(max(8, h // 12), w)).astype(np.float32)
    b_img = Image.fromarray(np.clip(raw_b * 255.0, 0, 255).astype(np.uint8), mode="L")
    brush = np.asarray(b_img.resize((w, h), Image.Resampling.BILINEAR), dtype=np.float32) / 255.0
    fine = rng.normal(0.0, 0.05, size=(h, w)).astype(np.float32)
    brush = np.clip(brush + fine, 0.0, 1.0)

    # Crisp oriented micro-scratches
    sc_img = Image.new("L", (w, h), 0)
    dr = ImageDraw.Draw(sc_img)
    for _ in range(scratch_count):
        x0 = int(rng.integers(0, w))
        y0 = int(rng.integers(0, h))
        length = float(rng.uniform(10.0, w * 0.08))
        ang = float(rng.normal(0.0 if horizontal else math.pi * 0.5, 0.42))
        x1 = int(x0 + math.cos(ang) * length)
        y1 = int(y0 + math.sin(ang) * length)
        val = int(rng.integers(70, 210))
        dr.line([(x0, y0), (x1, y1)], fill=val, width=1)
    scratches = np.asarray(sc_img, dtype=np.float32) / 255.0
    return patina, brush, scratches


def _shade_height_metal(
    height: np.ndarray,
    base_rgb: tuple[float, float, float],
    patina: np.ndarray,
    brush: np.ndarray,
    scratches: np.ndarray,
    grime_strength: float = 0.28,
    bevel_strength: float = 0.42,
    light_dir: tuple[float, float, float] = (0.16, -0.58, 0.80),
    drip_seed: int = 77,
    wear_boost: float = 1.0,
) -> tuple[np.ndarray, np.ndarray, np.ndarray]:
    """
    Physically shades a 2D heightmap `height` (0..1) into authentic "used-universe"
    brushed & weathered Corellian durasteel:
    - Gently beveled 3D machined chamfers (no harsh cartoon ink outlines)
    - Multi-scale rolled mill-scale oxidation (cool slate + warm bronze-rust micro-pockets)
    - Gravity-driven vertical hydraulic oil/soot streaking below panel seams & rivets
    - Scuffed bare-steel specular edge wear along raised ridges & scratches
    Returns `(rgb_float_0_255, ao_0_1, edge_wear_0_1)`.
    """
    h_u8 = np.clip(height * 255.0, 0, 255).astype(np.uint8)
    # Soften 1px stairsteps slightly into physical 3D machined chamfers before computing normals
    h_smooth = np.asarray(Image.fromarray(h_u8, "L").filter(ImageFilter.GaussianBlur(radius=1.05)), dtype=np.float32) / 255.0
    gx = (np.roll(h_smooth, -1, axis=1) - np.roll(h_smooth, 1, axis=1)) * 0.5
    gy = (np.roll(h_smooth, -1, axis=0) - np.roll(h_smooth, 1, axis=0)) * 0.5
    scale_n = 9.0
    nx = -gx * scale_n
    ny = -gy * scale_n
    nz = np.ones_like(height)
    inv_l = 1.0 / np.sqrt(nx * nx + ny * ny + nz * nz + 1e-8)
    nx *= inv_l
    ny *= inv_l
    nz *= inv_l

    lx, ly, lz = light_dir
    l_mag = math.sqrt(lx * lx + ly * ly + lz * lz)
    lx, ly, lz = lx / l_mag, ly / l_mag, lz / l_mag
    ndotl = np.clip(nx * lx + ny * ly + nz * lz, 0.0, 1.0)
    # Subtle metallic half-vector grazing highlight along upper chamfers
    hx, hy, hz = lx, ly, lz + 1.0
    h_mag = math.sqrt(hx * hx + hy * hy + hz * hz)
    spec_bevel = np.clip((nx * hx + ny * hy + nz * hz) / h_mag, 0.0, 1.0) ** 14.0

    # Multi-radius cavity AO + convex edge-wear detection
    h_blur_s = np.asarray(Image.fromarray(h_u8, "L").filter(ImageFilter.GaussianBlur(radius=3.2)), dtype=np.float32) / 255.0
    h_blur_l = np.asarray(Image.fromarray(h_u8, "L").filter(ImageFilter.GaussianBlur(radius=10.5)), dtype=np.float32) / 255.0
    cavity = np.clip((h_blur_l - height) * 3.6 + (h_blur_s - height) * 2.1, 0.0, 1.0)
    ao = np.clip(1.0 - cavity * 0.70, 0.24, 1.0)
    edge_wear = np.clip((height - h_blur_s) * 4.8 * wear_boost, 0.0, 1.0)

    # Secondary high-frequency micro-pitting + warm/cool oxidation mottling
    H, W = height.shape
    pitting = _tileable_fbm(H, W, seed=drip_seed + 19, octaves=4, base_grid=24)
    # Gravity-driven vertical grime/oil streaks dripping downward from dark panel seams
    seam_src = np.clip((0.42 - height) * 3.5, 0.0, 1.0)
    drip = seam_src.copy()
    for step in range(1, 18):
        drip = np.maximum(drip, np.roll(seam_src, step * 2, axis=0) * (0.88 ** step))
    drip_noise = _tileable_fbm(H, W, seed=drip_seed, octaves=3, base_grid=16)
    drip_mask = np.clip(drip * np.clip((drip_noise - 0.36) * 2.2, 0.0, 1.0) * grime_strength * 0.95, 0.0, 0.42)

    # Compose base brushed alloy color with rolled patina, micro-pitting & warm/cool oxidation
    col = np.zeros((H, W, 3), dtype=np.float32)
    pat_mod = 0.80 + 0.34 * patina + (brush - 0.5) * 0.16 + (pitting - 0.5) * 0.10
    lit_mod = (1.0 - bevel_strength) + bevel_strength * (0.44 + 0.78 * ndotl)
    for c in range(3):
        col[:, :, c] = base_rgb[c] * pat_mod * lit_mod

    # Subtle warm rust-oxide & cool gunmetal oxidation pockets (Star Wars "used universe" metal!)
    rust_m = np.clip((patina * pitting - 0.34) * 1.9, 0.0, 0.24) * grime_strength * 2.0
    rust_col = np.array([92.0, 68.0, 50.0], dtype=np.float32)
    col = col * (1.0 - rust_m[:, :, None]) + rust_col[None, None, :] * rust_m[:, :, None]

    # Oily warm hydraulic soot/grime in recessed seams, cavities & vertical seam drips
    grime_col = np.array([28.0, 24.0, 20.0], dtype=np.float32)
    grime_mask = np.clip(cavity * (0.55 + 0.75 * patina) * grime_strength * 2.3 + drip_mask, 0.0, 0.82)
    col = col * (1.0 - grime_mask[:, :, None]) + grime_col[None, None, :] * grime_mask[:, :, None]

    # Exposed bright bare brushed steel along chipped bevel edges, scratches & grazing chamfers
    bare_steel = np.array([min(212.0, base_rgb[0] * 1.28 + 32.0),
                           min(214.0, base_rgb[1] * 1.28 + 32.0),
                           min(216.0, base_rgb[2] * 1.28 + 34.0)], dtype=np.float32)
    wear_m = np.clip(
        edge_wear * (0.38 + 0.56 * patina)
        + scratches * (0.18 + 0.26 * edge_wear + 0.10 * wear_boost)
        + spec_bevel * 0.22 * (1.0 - cavity),
        0.0,
        0.78,
    )
    col = col * (1.0 - wear_m[:, :, None]) + bare_steel[None, None, :] * wear_m[:, :, None]

    col *= ao[:, :, None]
    # Strict bloom-safe ceiling (<= 212)
    return np.clip(col, 0.0, 212.0), ao, wear_m


def _make_baremetal_alpha(
    ao: np.ndarray,
    wear_m: np.ndarray,
    brush: np.ndarray,
    base_alpha: float = 232.0,
    min_alpha: float = 148.0,
    extra_shiny_mask: np.ndarray | None = None,
) -> np.ndarray:
    """
    KOTOR II `envmaptexture CM_Baremetal` reflectivity mask:
    Lower alpha = stronger metallic reflection; higher alpha (~245..255) = matte grime/paint.
    """
    a = base_alpha - wear_m * 52.0 - (brush - 0.5) * 18.0 + (1.0 - ao) * 28.0
    if extra_shiny_mask is not None:
        a -= extra_shiny_mask * 74.0
    return np.clip(a, min_alpha, 254.0).astype(np.uint8)


def _save_rgba(path: Path, rgb: np.ndarray, alpha: np.ndarray | None = None) -> None:
    path.parent.mkdir(parents=True, exist_ok=True)
    rgb_u8 = np.clip(rgb, 0, 220).astype(np.uint8)
    if alpha is None:
        Image.fromarray(rgb_u8, mode="RGB").save(path, compress_level=6)
    else:
        a_u8 = np.clip(alpha, 0, 255).astype(np.uint8)
        rgba = np.concatenate([rgb_u8, a_u8[:, :, None]], axis=-1)
        Image.fromarray(rgba, mode="RGBA").save(path, compress_level=6)


def _draw_bevel_rect_h(dr: ImageDraw.ImageDraw, box: tuple[int, int, int, int], val: int, border_val: int = 80, bw: int = 4) -> None:
    x0, y0, x1, y1 = box
    dr.rectangle([x0, y0, x1, y1], fill=border_val)
    if x1 - x0 > 2 * bw and y1 - y0 > 2 * bw:
        dr.rectangle([x0 + bw, y0 + bw, x1 - bw, y1 - bw], fill=val)


def _draw_bolt_h(dr: ImageDraw.ImageDraw, cx: int, cy: int, r: int = 7) -> None:
    dr.ellipse([cx - r - 2, cy - r - 2, cx + r + 2, cy + r + 2], fill=72)
    dr.ellipse([cx - r, cy - r, cx + r, cy + r], fill=215)
    dr.ellipse([cx - r // 2, cy - r // 2, cx + r // 2, cy + r // 2], fill=135)


# ---------------------------------------------------------------------------
# 1. Twin Vertical Bulkhead Armor Plates (`leh_wall01.png` & `ebo_ptch.png`)
# ---------------------------------------------------------------------------

def build_twin_bulkhead(out_path: Path, base_rgb: tuple[float, float, float], seed: int, with_alpha: bool = True) -> None:
    S = 1024
    h_img = Image.new("L", (S, S), 148)
    dr = ImageDraw.Draw(h_img)
    shiny_img = Image.new("L", (S, S), 0)
    sdr = ImageDraw.Draw(shiny_img)

    # Top & bottom structural mounting flanges + dark recess channels
    dr.rectangle([0, 0, S, 36], fill=168)
    dr.rectangle([0, 36, S, 52], fill=54)
    dr.rectangle([0, S - 52, S, S - 36], fill=54)
    dr.rectangle([0, S - 36, S, S], fill=168)

    # Twin side-by-side beveled armored bulkhead panels (x=0..512, 512..1024)
    for px in (0, 512):
        # Deep center vertical seam & flanking side grooves
        dr.rectangle([px, 44, px + 14, S - 44], fill=48)
        dr.rectangle([px + 498, 44, px + 512, S - 44], fill=48)
        # Raised outer frame rail + recessed central flat armor plate
        dr.rectangle([px + 14, 52, px + 498, S - 52], fill=182)
        dr.rectangle([px + 34, 68, px + 478, S - 68], fill=142)
        # Subtle inner stamped border groove
        dr.rectangle([px + 42, 76, px + 470, S - 76], outline=118, width=3)
        # Signature side rectangular latch notches (exact vanilla vertical positions!)
        for ny in (224, 736):
            dr.rectangle([px + 10, ny, px + 36, ny + 68], fill=56)
            dr.rectangle([px + 476, ny, px + 502, ny + 68], fill=56)
            sdr.rectangle([px + 14, ny + 6, px + 32, ny + 62], fill=160)
            sdr.rectangle([px + 480, ny + 6, px + 498, ny + 62], fill=160)
        # Twin vertical columns of 7 machined recessed hex bolts per panel
        for by in (86, 232, 368, 512, 656, 792, 938):
            _draw_bolt_h(dr, px + 60, by, 7)
            _draw_bolt_h(dr, px + 452, by, 7)
            sdr.ellipse([px + 52, by - 8, px + 68, by + 8], fill=220)
            sdr.ellipse([px + 444, by - 8, px + 460, by + 8], fill=220)
        # Top & bottom mechanical clamp brackets
        for cx in (px + 166, px + 320):
            dr.rectangle([cx - 38, 38, cx + 38, 60], fill=194)
            dr.rectangle([cx - 38, S - 60, cx + 38, S - 38], fill=194)
            sdr.rectangle([cx - 36, 40, cx + 36, 58], fill=150)
            sdr.rectangle([cx - 36, S - 58, cx + 36, S - 40], fill=150)
        # Subtle horizontal weld/seam stress lines inside plate
        for sy in (310, 688):
            dr.line([(px + 46, sy), (px + 466, sy)], fill=128, width=2)

    height = np.asarray(h_img, dtype=np.float32) / 255.0
    shiny = np.asarray(shiny_img, dtype=np.float32) / 255.0
    patina, brush, scratches = _brushed_metal_field(S, S, seed=seed, horizontal=False, scratch_count=460)
    rgb, ao, wear = _shade_height_metal(
        height, base_rgb, patina, brush, scratches, grime_strength=0.34, bevel_strength=0.44, drip_seed=seed + 31, wear_boost=1.15
    )
    # Subtle per-panel milled alloy tonal variation (right armor plate slightly cooler/darker)
    rgb[:, 512:, 0] *= 0.965
    rgb[:, 512:, 2] *= 1.02
    alpha = _make_baremetal_alpha(ao, wear, brush, base_alpha=230.0, min_alpha=128.0, extra_shiny_mask=shiny) if with_alpha else None
    _save_rgba(out_path, rgb, alpha)


# ---------------------------------------------------------------------------
# 2. 2x2 Bolted Corrugated Tread Deck Plates (`leh_floor05.png` & `ebo_ptch2.png`)
# ---------------------------------------------------------------------------

def build_deck_floor(out_path: Path, base_rgb: tuple[float, float, float], seed: int) -> None:
    S = 1024
    h_img = Image.new("L", (S, S), 118)
    dr = ImageDraw.Draw(h_img)
    shiny_img = Image.new("L", (S, S), 0)
    sdr = ImageDraw.Draw(shiny_img)

    for qy in (0, 512):
        for qx in (0, 512):
            # Deep plate border trench
            dr.rectangle([qx, qy, qx + 512, qy + 512], fill=48)
            dr.rectangle([qx + 10, qy + 10, qx + 502, qy + 502], fill=152)
            # Top recessed deck-plate lift handle slot + 4 corner tie-down latches
            dr.rectangle([qx + 136, qy + 22, qx + 376, qy + 54], fill=86)
            dr.rectangle([qx + 144, qy + 28, qx + 368, qy + 48], fill=134)
            for lx, ly in [(qx + 22, qy + 24), (qx + 432, qy + 24), (qx + 22, qy + 468), (qx + 432, qy + 468)]:
                dr.rectangle([lx, ly, lx + 58, ly + 22], fill=208)
                dr.rectangle([lx + 8, ly + 6, lx + 50, ly + 16], fill=44)
                sdr.rectangle([lx, ly, lx + 58, ly + 22], fill=210)
            # 7 raised heavy corrugated horizontal tread ribs per plate (exact 1:1 vanilla rhythm!)
            for i in range(7):
                ry0 = qy + 76 + i * 54
                dr.rectangle([qx + 18, ry0, qx + 494, ry0 + 34], fill=182)
                dr.rectangle([qx + 18, ry0 + 34, qx + 494, ry0 + 50], fill=98)
                # Micro anti-slip knurling notches along rib top
                for kx in range(qx + 32, qx + 484, 32):
                    dr.line([(kx, ry0 + 4), (kx + 12, ry0 + 4)], fill=198, width=2)
                sdr.rectangle([qx + 24, ry0 + 4, qx + 488, ry0 + 30], fill=125)

    height = np.asarray(h_img, dtype=np.float32) / 255.0
    shiny = np.asarray(shiny_img, dtype=np.float32) / 255.0
    # Heavy boot-traffic deck scuffs: dense crossed scratches + gritty oil-filled channels!
    patina, brush, sc_h = _brushed_metal_field(S, S, seed=seed, horizontal=True, scratch_count=680)
    _, _, sc_v = _brushed_metal_field(S, S, seed=seed + 55, horizontal=False, scratch_count=420)
    scratches = np.clip(sc_h + sc_v * 0.72, 0.0, 1.0)
    rgb, ao, wear = _shade_height_metal(
        height, base_rgb, patina, brush, scratches, grime_strength=0.42, bevel_strength=0.46, drip_seed=seed + 71, wear_boost=1.35
    )
    # Subtle per-tile alloy shift across the 4 bolted deck plates so floors never look tiled flat
    rgb[:512, 512:] *= np.array([0.96, 0.97, 0.99], dtype=np.float32)
    rgb[512:, :512] *= np.array([1.02, 1.00, 0.97], dtype=np.float32)
    alpha = _make_baremetal_alpha(ao, wear, brush, base_alpha=234.0, min_alpha=146.0, extra_shiny_mask=shiny * 0.72)
    _save_rgba(out_path, rgb, alpha)


# ---------------------------------------------------------------------------
# 3. 4-Tier Industrial Corridor Bulkheads (`leh_blwall01.png`, `leh_grwall01.png`, `leh_blwall05.png`)
# ---------------------------------------------------------------------------

def build_corridor_4tier(
    out_path: Path,
    base_rgb: tuple[float, float, float],
    seed: int,
    variant: str,  # "blwall01" | "grwall01" | "blwall05"
    with_alpha: bool = True,
) -> None:
    S = 1024
    h_img = Image.new("L", (S, S), 132)
    dr = ImageDraw.Draw(h_img)
    shiny_img = Image.new("L", (S, S), 0)
    sdr = ImageDraw.Draw(shiny_img)

    def draw_wide_twin_tier(y0: int, center_hatch: bool = False) -> None:
        dr.rectangle([0, y0, S, y0 + 256], fill=136)
        dr.rectangle([0, y0, S, y0 + 18], fill=182)
        dr.rectangle([0, y0 + 18, S, y0 + 30], fill=54)
        dr.rectangle([0, y0 + 226, S, y0 + 240], fill=54)
        dr.rectangle([0, y0 + 240, S, y0 + 256], fill=174)
        # Twin long recessed horizontal bulkhead plates
        for px in (0, 512):
            dr.rectangle([px + 10, y0 + 32, px + 502, y0 + 222], fill=160)
            dr.rectangle([px + 22, y0 + 44, px + 490, y0 + 210], fill=142)
            for bx in (px + 42, px + 256, px + 470):
                _draw_bolt_h(dr, bx, y0 + 56, 5)
                _draw_bolt_h(dr, bx, y0 + 198, 5)
        if center_hatch:
            # Iconic centered access hatch + 3 horizontal louvers (leh_blwall05 row 1!)
            _draw_bevel_rect_h(dr, (382, y0 + 28, 642, y0 + 222), 186, border_val=52, bw=8)
            for li in range(3):
                ly = y0 + 78 + li * 36
                dr.rectangle([416, ly, 480, ly + 18], fill=62)
                dr.rectangle([420, ly + 4, 476, ly + 14], fill=204)
                sdr.rectangle([416, ly, 480, ly + 18], fill=200)

    def draw_modular_louver_tier(y0: int) -> None:
        dr.rectangle([0, y0, S, y0 + 256], fill=124)
        dr.rectangle([0, y0 + 192, S, y0 + 216], fill=64)  # lower conduit track
        dr.rectangle([0, y0 + 216, S, y0 + 256], fill=152)
        # 5 segmented beveled wall panels across width (exact 1:1 vanilla bay widths!)
        bays = [(12, 138), (162, 418), (434, 554), (590, 718), (754, 1012)]
        for idx, (bx0, bx1) in enumerate(bays):
            _draw_bevel_rect_h(dr, (bx0, y0 + 16, bx1, y0 + 188), 178, border_val=56, bw=6)
            if idx in (1, 4):
                # Triple horizontal ventilation louvers
                lx0 = bx0 + 30
                for li in range(3):
                    ly = y0 + 60 + li * 34
                    dr.rectangle([lx0, ly, lx0 + 64, ly + 18], fill=54)
                    dr.rectangle([lx0 + 4, ly + 4, lx0 + 60, ly + 14], fill=220)
                    sdr.rectangle([lx0, ly, lx0 + 64, ly + 18], fill=235)
            for rx in (bx0 + 18, bx1 - 18):
                _draw_bolt_h(dr, rx, y0 + 34, 5)
                _draw_bolt_h(dr, rx, y0 + 172, 5)
        # Clamps along lower conduit groove
        for cx in (68, 168, 376, 650, 864):
            dr.rectangle([cx - 10, y0 + 186, cx + 10, y0 + 224], fill=198)
            sdr.rectangle([cx - 10, y0 + 186, cx + 10, y0 + 224], fill=180)

    def draw_girder_channel_tier(y0: int) -> None:
        dr.rectangle([0, y0, S, y0 + 256], fill=138)
        dr.rectangle([0, y0 + 114, S, y0 + 148], fill=42)  # deep central horizontal shadow trough
        dr.rectangle([0, y0 + 96, S, y0 + 114], fill=188)
        dr.rectangle([0, y0 + 148, S, y0 + 166], fill=188)
        # Bolt clamp brackets straddling the center structural channel
        for bx in (136, 368, 668, 888):
            dr.rectangle([bx - 22, y0 + 26, bx + 22, y0 + 94], fill=168, outline=58, width=3)
            dr.rectangle([bx - 22, y0 + 168, bx + 22, y0 + 234], fill=168, outline=58, width=3)
            _draw_bolt_h(dr, bx - 10, y0 + 52, 5)
            _draw_bolt_h(dr, bx + 10, y0 + 52, 5)
            _draw_bolt_h(dr, bx - 10, y0 + 202, 5)
            _draw_bolt_h(dr, bx + 10, y0 + 202, 5)
        # Signature double-U pipe clamp bracket on left
        dr.rectangle([120, y0 + 24, 166, y0 + 98], fill=62)
        dr.rectangle([128, y0 + 30, 158, y0 + 92], fill=186)

    def draw_pipe_louver_tier(y0: int) -> None:
        dr.rectangle([0, y0, S, y0 + 256], fill=140)
        # Twin recessed horizontal pipe / radiator louver bays (x=12..502, 522..1012)
        for bx0, bx1 in ((10, 502), (522, 1014)):
            dr.rectangle([bx0, y0 + 32, bx1, y0 + 188], fill=34)
            for pi in range(4):
                py0 = y0 + 42 + pi * 35
                # Cylindrical gradient shaded pipe bar
                for dy in range(24):
                    frac = math.sin((dy + 0.5) / 24.0 * math.pi)
                    v = int(68 + 158 * (frac ** 0.7))
                    dr.line([(bx0 + 4, py0 + dy), (bx1 - 4, py0 + dy)], fill=v)
                sdr.rectangle([bx0 + 4, py0 + 4, bx1 - 4, py0 + 18], fill=215)
        # Lower edge bolt plates
        dr.rectangle([0, y0 + 194, S, y0 + 256], fill=154)
        for lx in (84, 240, 412, 608, 780, 940):
            dr.rectangle([lx - 26, y0 + 222, lx + 26, y0 + 244], fill=184, outline=64, width=2)

    if variant == "blwall05":
        draw_wide_twin_tier(0, center_hatch=False)
        draw_wide_twin_tier(256, center_hatch=True)
        draw_modular_louver_tier(512)
        draw_wide_twin_tier(768, center_hatch=False)
    else:
        # Both leh_blwall01 & leh_grwall01 share this exact 4-tier structural layout!
        draw_modular_louver_tier(0)
        draw_wide_twin_tier(256, center_hatch=False)
        draw_girder_channel_tier(512)
        draw_pipe_louver_tier(768)

    height = np.asarray(h_img, dtype=np.float32) / 255.0
    shiny = np.asarray(shiny_img, dtype=np.float32) / 255.0
    patina, brush, scratches = _brushed_metal_field(S, S, seed=seed, horizontal=True, scratch_count=520)
    rgb, ao, wear = _shade_height_metal(
        height, base_rgb, patina, brush, scratches, grime_strength=0.32, bevel_strength=0.44, drip_seed=seed + 41, wear_boost=1.18
    )
    # Subtle per-tier alloy tone variation across the 4 horizontal bulkhead courses
    rgb[256:512, :] *= np.array([0.97, 0.99, 1.02], dtype=np.float32)
    rgb[512:768, :] *= np.array([1.03, 1.00, 0.96], dtype=np.float32)
    alpha = _make_baremetal_alpha(ao, wear, brush, base_alpha=232.0, min_alpha=88.0, extra_shiny_mask=shiny) if with_alpha else None
    _save_rgba(out_path, rgb, alpha)


def build_flight_chair_chassis(out_path: Path, seed: int = 191) -> None:
    """
    1024x1024 RGBA (`CM_Baremetal`) dedicated machined dark anodized gunmetal & ribbed
    carbon-titanium flight-chair chassis texture (`ebop__cockpit_chair01__leh_blwall05.png`,
    `ebob__cockpit_chair08__leh_blwall05.png`, `ebob__cockpit_chair09__leh_blwall05.png`).
    Replaces wall-vent slits on the chair headrest/backrest with authentic padded charcoal
    headrest ribs, reinforced seat shell seams, and brushed titanium bolster brackets!
    """
    S = 1024
    h_img = Image.new("L", (S, S), 138)
    dr = ImageDraw.Draw(h_img)
    shiny_img = Image.new("L", (S, S), 0)
    sdr = ImageDraw.Draw(shiny_img)

    # Top & bottom machined seat-frame shell bands with reinforcement ribs
    for y0 in (0, 256, 768):
        dr.rectangle([0, y0, S, y0 + 256], fill=136)
        dr.rectangle([0, y0, S, y0 + 16], fill=180)
        dr.rectangle([0, y0 + 16, S, y0 + 28], fill=58)
        dr.rectangle([0, y0 + 228, S, y0 + 240], fill=58)
        dr.rectangle([0, y0 + 240, S, y0 + 256], fill=174)
        for px in (0, 512):
            dr.rectangle([px + 14, y0 + 34, px + 498, y0 + 220], fill=162)
            dr.rectangle([px + 28, y0 + 48, px + 484, y0 + 206], fill=144)
            # Machined stiffening spine ribs on chair backrest shell
            for ry in (y0 + 82, y0 + 128, y0 + 174):
                dr.rectangle([px + 42, ry - 5, px + 470, ry + 5], fill=166)
                sdr.rectangle([px + 42, ry - 3, px + 470, ry + 3], fill=130)
            for bx in (px + 46, px + 256, px + 466):
                _draw_bolt_h(dr, bx, y0 + 58, 5)
                _draw_bolt_h(dr, bx, y0 + 196, 5)

    # Center headrest pad zone (y=256..512, x=370..654) — quilted leather headrest ribs instead of wall vents!
    _draw_bevel_rect_h(dr, (372, 276, 652, 488), 178, border_val=56, bw=8)
    for ry in range(298, 472, 28):
        dr.rectangle([394, ry, 630, ry + 18], fill=168)
        dr.rectangle([394, ry + 18, 630, ry + 26], fill=92)

    # Lower bolster & armrest bracket strip (y=512..768) — reinforced contoured metallic struts
    dr.rectangle([0, 512, S, 768], fill=128)
    dr.rectangle([0, 706, S, 728], fill=58)
    dr.rectangle([0, 728, S, 768], fill=158)
    for bx0, bx1 in ((14, 146), (164, 422), (438, 562), (586, 724), (748, 1010)):
        _draw_bevel_rect_h(dr, (bx0, 528, bx1, 700), 170, border_val=60, bw=6)
        for ry in (566, 612, 658):
            dr.rectangle([bx0 + 22, ry, bx1 - 22, ry + 12], fill=152)
        for rx in (bx0 + 18, bx1 - 18):
            _draw_bolt_h(dr, rx, 546, 5)
            _draw_bolt_h(dr, rx, 682, 5)

    height = np.asarray(h_img, dtype=np.float32) / 255.0
    shiny = np.asarray(shiny_img, dtype=np.float32) / 255.0
    patina, brush, scratches = _brushed_metal_field(S, S, seed=seed, horizontal=True, scratch_count=460)
    rgb, ao, wear = _shade_height_metal(
        height, (82.0, 92.0, 98.0), patina, brush, scratches, grime_strength=0.30, bevel_strength=0.44, drip_seed=seed + 13, wear_boost=1.25
    )
    # Warm dark padded charcoal-oxblood headrest cushion tint in headrest bolster zone
    rgb[288:476, 386:638, 0] *= 0.88
    rgb[288:476, 386:638, 1] *= 0.78
    rgb[288:476, 386:638, 2] *= 0.72
    alpha = _make_baremetal_alpha(ao, wear, brush, base_alpha=226.0, min_alpha=110.0, extra_shiny_mask=shiny)
    _save_rgba(out_path, rgb, alpha)


# ---------------------------------------------------------------------------
# 4. HERO EXPOSED WIRES, HYDRAULIC PISTONS & CABLE LOOMS (`leh_brwall03.png`)
# ---------------------------------------------------------------------------

def build_leh_brwall03(out_path: Path) -> None:
    """
    1024x1024 RGBA (`CM_Baremetal`) faithful 1:1 overhaul of the Ebon Hawk's beloved exposed
    Corellian machinery wall:
      - Row 0 (0..256): Warm bronze-tan beveled armor plates over exposed rear piping & clamp struts
      - Row 1 (256..512): Staggered riveted access panels & recessed horizontal cable channels
      - Row 2 (512..768) & Row 3 (768..1024): Deep shadowed open machinery bays packed with gleaming
        chrome hydraulic pistons, brass collars, braided copper/slate wire looms, ribbed black
        flex-hoses, valve manifolds, and bolted steel retention clamps!
    """
    S = 1024
    h_img = Image.new("L", (S, S), 132)
    dr = ImageDraw.Draw(h_img)
    shiny_img = Image.new("L", (S, S), 0)
    sdr = ImageDraw.Draw(shiny_img)

    # Structural warm bronze-steel framing beams between all 4 horizontal rows & center x=512
    for ry in (0, 256, 512, 768):
        dr.rectangle([0, ry, S, ry + 20], fill=168)
        dr.rectangle([0, ry + 236, S, ry + 256], fill=168)
        dr.rectangle([502, ry, 522, ry + 256], fill=168)

    # --- ROW 0 (0..256): Armored Panels + Upper Structural Strut Clamps over Pipes ---
    for hx in (0, 512):
        # Deep cavity behind panels with horizontal piping
        dr.rectangle([hx + 12, 20, hx + 500, 232], fill=34)
        for py in (42, 78, 120, 162, 198):
            for dy in range(18):
                v = int(60 + 135 * math.sin((dy + 0.5) / 18.0 * math.pi))
                dr.line([(hx + 16, py + dy), (hx + 496, py + dy)], fill=v)
        # 5 vertical upper clamp struts
        for sx in (58, 154, 254, 354, 448):
            _draw_bevel_rect_h(dr, (hx + sx - 18, 20, hx + sx + 18, 86), 212, border_val=76, bw=4)
            sdr.rectangle([hx + sx - 14, 24, hx + sx + 14, 82], fill=165)
        # 3 heavy armored wall plates per half
        plates = [(32, 76, 200, 224), (224, 98, 306, 206), (328, 76, 488, 224)]
        for bx0, by0, bx1, by1 in plates:
            _draw_bevel_rect_h(dr, (hx + bx0, by0, hx + bx1, by1), 174, border_val=64, bw=5)
            _draw_bolt_h(dr, hx + bx0 + 16, by0 + 16, 4)
            _draw_bolt_h(dr, hx + bx1 - 16, by0 + 16, 4)
            _draw_bolt_h(dr, hx + bx0 + 16, by1 - 16, 4)
            _draw_bolt_h(dr, hx + bx1 - 16, by1 - 16, 4)
        # Raised handle/latch blocks on plates
        _draw_bevel_rect_h(dr, (hx + 50, 126, hx + 86, 152), 200, border_val=70, bw=3)
        _draw_bevel_rect_h(dr, (hx + 120, 124, hx + 184, 140), 200, border_val=70, bw=3)
        _draw_bevel_rect_h(dr, (hx + 120, 152, hx + 184, 168), 200, border_val=70, bw=3)
        _draw_bevel_rect_h(dr, (hx + 344, 126, hx + 382, 152), 200, border_val=70, bw=3)
        _draw_bevel_rect_h(dr, (hx + 422, 126, hx + 462, 152), 200, border_val=70, bw=3)

    # --- ROW 1 (256..512): Staggered Riveted Doors & Lower Cable Channel ---
    for hx in (0, 512):
        dr.rectangle([hx + 12, 276, hx + 500, 490], fill=48)
        # Exposed horizontal cable lines behind staggered plates
        for py in (388, 408, 428, 448):
            dr.rectangle([hx + 16, py, hx + 496, py + 10], fill=124)
        staggered = [
            (18, 282, 92, 434), (96, 282, 142, 352), (148, 314, 240, 386),
            (244, 284, 322, 434), (348, 282, 438, 434), (446, 312, 496, 392),
        ]
        for bx0, by0, bx1, by1 in staggered:
            _draw_bevel_rect_h(dr, (hx + bx0, by0, hx + bx1, by1), 168, border_val=58, bw=4)
            _draw_bolt_h(dr, hx + bx0 + 12, by0 + 12, 3)
            _draw_bolt_h(dr, hx + bx1 - 12, by1 - 12, 3)
        # Lower edge utility boxes
        for ux0, ux1 in ((142, 198), (206, 260), (318, 386)):
            _draw_bevel_rect_h(dr, (hx + ux0, 444, hx + ux1, 488), 182, border_val=64, bw=3)

    # Shade Rows 0 & 1 first as warm Corellian bronze-taupe brushed durasteel
    height = np.asarray(h_img, dtype=np.float32) / 255.0
    shiny = np.asarray(shiny_img, dtype=np.float32) / 255.0
    patina, brush, scratches = _brushed_metal_field(S, S, seed=403, horizontal=True, scratch_count=420)
    rgb, ao, wear = _shade_height_metal(
        height, (132.0, 122.0, 110.0), patina, brush, scratches, grime_strength=0.34, bevel_strength=0.40
    )

    # --- ROW 2 (512..768) & ROW 3 (768..1024): HYPER-DETAILED EXPOSED HYDRAULICS & WIRE LOOMS! ---
    # Paint rich metallic pipes, braided copper/blue/amber wires, ribbed hoses & bolted clamps
    # directly into an RGB overlay + shiny metal mask inside the 4 recessed bays!
    bay_img = Image.fromarray(np.clip(rgb, 0, 220).astype(np.uint8), mode="RGB")
    bdr = ImageDraw.Draw(bay_img)

    def draw_cyl_pipe(x0: int, x1: int, cy: int, rad: int, col: tuple[int, int, int], ribbed: bool = False) -> None:
        for dy in range(-rad, rad + 1):
            t = dy / max(1.0, float(rad))
            lit = math.sqrt(max(0.0, 1.0 - t * t))
            spec = max(0.0, 1.0 - abs(t + 0.35) * 2.6) ** 2.2
            c_r = min(214, int(col[0] * (0.28 + 0.72 * lit) + spec * 78))
            c_g = min(214, int(col[1] * (0.28 + 0.72 * lit) + spec * 78))
            c_b = min(216, int(col[2] * (0.28 + 0.72 * lit) + spec * 82))
            bdr.line([(x0, cy + dy), (x1, cy + dy)], fill=(c_r, c_g, c_b))
        if ribbed:
            for rx in range(x0 + 4, x1 - 4, 8):
                bdr.line([(rx, cy - rad), (rx, cy + rad)], fill=(18, 20, 24), width=2)
        sdr.rectangle([x0, cy - rad + 2, x1, cy + rad - 2], fill=210 if not ribbed else 90)

    def draw_collar(cx: int, cy: int, w_c: int, rad: int, col: tuple[int, int, int]) -> None:
        x0, x1 = cx - w_c // 2, cx + w_c // 2
        bdr.rectangle([x0 - 2, cy - rad - 3, x1 + 2, cy + rad + 3], fill=(16, 18, 22))
        draw_cyl_pipe(x0, x1, cy, rad + 2, col, ribbed=False)
        bdr.line([(x0, cy - rad - 2), (x0, cy + rad + 2)], fill=(28, 30, 34), width=1)
        bdr.line([(x1, cy - rad - 2), (x1, cy + rad + 2)], fill=(28, 30, 34), width=1)

    # 4 recessed machinery bays: Row 2 Left/Right, Row 3 Left/Right
    bay_defs = [
        (16, 534, 496, 746, 0),
        (528, 534, 1008, 746, 1),
        (16, 790, 496, 1002, 2),
        (528, 790, 1008, 1002, 3),
    ]
    for bx0, by0, bx1, by1, bid in bay_defs:
        # Deep dark shadowed interior cavity + rear structural ribs
        bdr.rectangle([bx0, by0, bx1, by1], fill=(16, 18, 22), outline=(72, 68, 62), width=3)
        for rx in range(bx0 + 36, bx1 - 24, 52):
            bdr.rectangle([rx, by0 + 4, rx + 10, by1 - 4], fill=(28, 30, 34))

        # Background small braided conduit wires (weathered copper, Republic crimson, slate-blue, amber-ochre)
        wire_specs = [
            (by0 + 16, 4, (144, 86, 52)),   # oxidized copper power bundle
            (by0 + 28, 3, (148, 56, 44)),   # weathered Republic crimson signal loom
            (by0 + 38, 3, (74, 108, 134)),  # shielded cobalt-slate data loom
            (by0 + 48, 3, (108, 112, 118)), # steel hydraulic capillary
            (by0 + 108, 5, (42, 46, 52)),   # ribbed flex conduit
            (by0 + 124, 4, (156, 124, 68)), # brass/ochre fuel line
            (by0 + 184, 4, (74, 98, 122)),  # slate sensor wire loom
            (by0 + 198, 5, (128, 82, 52)),  # braided copper ground cable
        ]
        for wy, wr, wcol in wire_specs:
            draw_cyl_pipe(bx0 + 6, bx1 - 6, wy, wr, wcol, ribbed=(wr >= 5 and wcol[0] < 60))

        # Foreground hero chrome hydraulic piston rods & pressurized steel pipes!
        hero_pipes = [
            (by0 + 64, 11, (172, 176, 180), False),  # heavy chrome main hydraulic piston
            (by0 + 89, 7, (58, 64, 70), True),       # heavy ribbed flex hydraulic hose
            (by0 + 146, 12, (162, 166, 170), False), # secondary gleaming alloy coolant line
            (by0 + 170, 7, (114, 118, 122), False),  # lower steel return pipe
        ]
        for py, prad, pcol, prib in hero_pipes:
            draw_cyl_pipe(bx0 + 6, bx1 - 6, py, prad, pcol, ribbed=prib)
            # Subtle braided stainless-steel diamond cross-hatch sheen on lower return line
            if prad == 7 and not prib:
                for rx in range(bx0 + 10, bx1 - 10, 10):
                    bdr.line([(rx, py - 5), (rx + 6, py + 5)], fill=(154, 158, 162), width=1)
                    bdr.line([(rx + 6, py - 5), (rx, py + 5)], fill=(68, 72, 76), width=1)
            # Machined brass/gunmetal hydraulic pressure couplings & piston collars
            for frac in (0.18, 0.44, 0.72, 0.88):
                cx = int(bx0 + (bx1 - bx0) * frac) + (bid * 17) % 28 - 14
                ccol = (164, 136, 82) if (int(frac * 10) % 2 == 0) else (84, 90, 96)
                draw_collar(cx, py, 20, prad, ccol)
        # Black industrial zip-tie / cable clamp bands bundling the upper wires
        for zx in range(bx0 + 52, bx1 - 36, 78):
            bdr.rectangle([zx, by0 + 10, zx + 6, by0 + 52], fill=(22, 24, 28), outline=(58, 60, 64))
            bdr.rectangle([zx + 22, by0 + 178, zx + 28, by0 + 204], fill=(22, 24, 28), outline=(58, 60, 64))

        # Heavy bolted vertical steel retention brackets & junction boxes matching vanilla Row 3 plates
        if bid in (2, 3):
            # Row 3 iconic bolted inspection plate + recessed mini pressure gauge
            px_plate = bx0 + (182 if bid == 2 else 210)
            bdr.rectangle([px_plate, by0 + 10, px_plate + 88, by1 - 10], fill=(112, 108, 100), outline=(36, 34, 30), width=3)
            bdr.rectangle([px_plate + 8, by0 + 18, px_plate + 80, by1 - 18], fill=(128, 124, 116), outline=(82, 78, 72), width=2)
            # Mini brass-rimmed hydraulic pressure gauge mounted on inspection plate
            gx_c, gy_c = px_plate + 44, (by0 + by1) // 2
            bdr.ellipse([gx_c - 15, gy_c - 15, gx_c + 15, gy_c + 15], fill=(28, 32, 34), outline=(146, 128, 86), width=2)
            bdr.ellipse([gx_c - 11, gy_c - 11, gx_c + 11, gy_c + 11], fill=(182, 186, 174))
            bdr.line([(gx_c, gy_c), (gx_c + 7, gy_c - 6)], fill=(188, 42, 28), width=2)
            for ry_b in (by0 + 30, by1 - 30):
                bdr.ellipse([px_plate + 16, ry_b - 5, px_plate + 26, ry_b + 5], fill=(184, 186, 188), outline=(42, 42, 44))
                bdr.ellipse([px_plate + 62, ry_b - 5, px_plate + 72, ry_b + 5], fill=(184, 186, 188), outline=(42, 42, 44))
        for str_x in (bx0 + 98, bx0 + 336):
            bdr.rectangle([str_x, by0 + 4, str_x + 14, by1 - 4], fill=(92, 90, 86), outline=(24, 24, 26), width=2)
            for by_b in (by0 + 22, by0 + 106, by1 - 22):
                bdr.ellipse([str_x + 3, by_b - 4, str_x + 11, by_b + 4], fill=(192, 194, 196))

        # Subtle dark oil seepage shadow along bottom inner lip of recessed machinery bay
        for oy in range(14):
            alpha_o = (14 - oy) / 14.0 * 0.45
            y_cur = by1 - 3 - oy
            bdr.line([(bx0 + 3, y_cur), (bx1 - 3, y_cur)], fill=(int(18 * (1.0 - alpha_o)), int(16 * (1.0 - alpha_o)), int(15 * (1.0 - alpha_o))))

        # Outer metallic rim bevel around bay opening
        bdr.rectangle([bx0 - 2, by0 - 2, bx1 + 2, by1 + 2], outline=(42, 38, 34), width=3)

    final_rgb = np.asarray(bay_img, dtype=np.float32)
    # Add subtle micro-grain over the machinery bays so they blend seamlessly with the steel hull
    rng = np.random.default_rng(404)
    final_rgb = np.clip(final_rgb + rng.normal(0.0, 2.8, size=(S, S, 1)), 0.0, 214.0)
    shiny_final = np.asarray(shiny_img, dtype=np.float32) / 255.0
    alpha = _make_baremetal_alpha(ao, wear, brush, base_alpha=236.0, min_alpha=155.0, extra_shiny_mask=shiny_final)
    _save_rgba(out_path, final_rgb, alpha)


# ---------------------------------------------------------------------------
# 5. Perforated Industrial Metal Vent Grate (`leh_blwall04.png`)
# ---------------------------------------------------------------------------

def build_leh_blwall04(out_path: Path) -> None:
    S = 512
    yy, xx = np.mgrid[0:S, 0:S].astype(np.float32)
    # Seamless hexagonal-staggered stamped circular perforations (exact vanilla density ~20x20!)
    pitch_x = S / 20.0
    pitch_y = S / 22.0
    row_i = np.floor(yy / pitch_y)
    ox = (row_i % 2.0) * (pitch_x * 0.5)
    dx = ((xx + ox) % pitch_x) - pitch_x * 0.5
    dy = (yy % pitch_y) - pitch_y * 0.5
    dist = np.sqrt(dx * dx + dy * dy)
    r_hole = pitch_x * 0.34

    # Smooth stamped bevel lip around each hole
    hole_m = np.clip((r_hole - dist) / 1.8, 0.0, 1.0)
    bevel_h = np.clip((dist - r_hole) / 4.2, 0.0, 1.0)
    height = 0.25 + 0.65 * bevel_h
    patina, brush, scratches = _brushed_metal_field(S, S, seed=405, horizontal=True, scratch_count=160)
    rgb, ao, wear = _shade_height_metal(height, (134.0, 134.0, 128.0), patina, brush, scratches, grime_strength=0.22, bevel_strength=0.45)
    # Deep matte dark interior inside perforated vent holes
    rgb = rgb * (1.0 - hole_m[:, :, None]) + np.array([14.0, 15.0, 17.0])[None, None, :] * hole_m[:, :, None]
    alpha = np.clip(210.0 + hole_m * 42.0 - wear * 28.0, 185.0, 252.0).astype(np.uint8)
    _save_rgba(out_path, rgb, alpha)


# ---------------------------------------------------------------------------
# 6. Cockpit Seat Stitched Flight-Deck Leather (`ebo_npip3.png`) & Pipe Metals
# ---------------------------------------------------------------------------

def build_ebo_npip3_alloy(out_path: Path) -> None:
    """
    512x512 authentic oxidized bronze-iron / verdigris-flecked hammered pipe alloy (`ebo_npip3.png`).
    Matches vanilla's aged industrial conduit metal used on overhead pipes (`Loft01..03`, `navpipe`).
    """
    S = 512
    pat1 = _tileable_fbm(S, S, seed=505, octaves=5, base_grid=8)
    pat2 = _tileable_fbm(S, S, seed=506, octaves=5, base_grid=20)
    pat3 = _tileable_fbm(S, S, seed=507, octaves=3, base_grid=48)
    height = np.clip(0.32 + 0.34 * pat1 + 0.22 * pat2 + 0.12 * pat3, 0.0, 1.0)
    _, brush, scratches = _brushed_metal_field(S, S, seed=508, horizontal=True, scratch_count=260)
    rgb, _, _ = _shade_height_metal(
        height, (92.0, 78.0, 68.0), pat1, brush, scratches, grime_strength=0.40, bevel_strength=0.38, drip_seed=509
    )
    # Subtle copper-rust & pale verdigris oxidation flecks matching vanilla `ebo_npip3`!
    copper_m = np.clip((pat2 - 0.56) * 2.4, 0.0, 0.45)
    verd_m = np.clip((pat3 * (1.0 - pat1) - 0.38) * 3.0, 0.0, 0.28)
    rgb = rgb * (1.0 - copper_m[:, :, None]) + np.array([138.0, 92.0, 58.0])[None, None, :] * copper_m[:, :, None]
    rgb = rgb * (1.0 - verd_m[:, :, None]) + np.array([76.0, 114.0, 108.0])[None, None, :] * verd_m[:, :, None]
    _save_rgba(out_path, rgb, None)


def build_ebo_npip3_leather(out_path: Path) -> None:
    """
    512x512 tactile distressed Corellian oxblood-umber flight-deck seat leather
    (`ebop__ck_scush__ebo_npip3.png` — strictly node-scoped to `ck_scush` seat cushions!).
    Slightly lifted warm umber highlights so under the cool blue cockpit lightmap the seats
    read clearly as worn stitched leather bolsters!
    """
    S = 512
    macro = _tileable_fbm(S, S, seed=501, octaves=4, base_grid=6)
    mid = _tileable_fbm(S, S, seed=502, octaves=4, base_grid=18)
    pebble = _tileable_fbm(S, S, seed=503, octaves=3, base_grid=56)
    yy, xx = np.mgrid[0:S, 0:S].astype(np.float32)
    rib_v = np.abs(np.sin(xx / S * math.tau * 4.0)) ** 0.35
    rib_h = np.abs(np.sin(yy / S * math.tau * 2.0)) ** 0.25
    seam_d = np.minimum(rib_v, rib_h)
    height = np.clip(0.35 + 0.30 * seam_d + 0.16 * mid + 0.18 * pebble, 0.0, 1.0)

    gx = (np.roll(height, -1, axis=1) - np.roll(height, 1, axis=1)) * 0.5
    gy = (np.roll(height, -1, axis=0) - np.roll(height, 1, axis=0)) * 0.5
    nx, ny, nz = -gx * 6.5, -gy * 6.5, np.ones_like(height)
    inv_l = 1.0 / np.sqrt(nx * nx + ny * ny + nz * nz + 1e-8)
    ndotl = np.clip((nx * 0.2 + ny * -0.5 + nz * 0.84) * inv_l, 0.0, 1.0)

    base = np.array([124.0, 88.0, 68.0], dtype=np.float32)
    worn_hi = np.array([164.0, 120.0, 92.0], dtype=np.float32)
    crease_lo = np.array([54.0, 38.0, 30.0], dtype=np.float32)

    worn_m = np.clip((macro - 0.32) * 1.45, 0.0, 1.0) * seam_d
    col = base[None, None, :] * (1.0 - worn_m[:, :, None]) + worn_hi[None, None, :] * worn_m[:, :, None]
    col *= (0.65 + 0.52 * ndotl)[:, :, None]
    crease_m = np.clip((1.0 - seam_d) * 0.82, 0.0, 0.76)
    col = col * (1.0 - crease_m[:, :, None]) + crease_lo[None, None, :] * crease_m[:, :, None]

    img = Image.fromarray(np.clip(col, 0, 212).astype(np.uint8), mode="RGB")
    dr = ImageDraw.Draw(img)
    for sx in (64, 192, 320, 448):
        for off in (-7, 7):
            for y in range(4, S, 12):
                dr.line([(sx + off, y), (sx + off, y + 6)], fill=(176, 144, 112), width=1)
    _save_rgba(out_path, np.asarray(img, dtype=np.float32), None)


def build_ebo_npip(out_path: Path) -> None:
    """512x512 weathered olive-bronze stepped bulkhead conduit & pipe casing trim."""
    S = 512
    h_img = Image.new("L", (S, S), 144)
    dr = ImageDraw.Draw(h_img)
    dr.rectangle([0, 0, S, 44], fill=174)
    dr.rectangle([0, 44, S, 64], fill=58)
    dr.rectangle([0, 64, S, 138], fill=158)
    dr.rectangle([168, 66, 368, 124], fill=132, outline=64, width=3)
    dr.rectangle([0, 138, S, 160], fill=62)
    dr.rectangle([0, 160, S, 294], fill=150)
    dr.rectangle([0, 294, S, 314], fill=66)
    dr.rectangle([0, 314, S, 462], fill=154)
    dr.rectangle([0, 462, S, S], fill=54)
    for bx in (64, 210, 340, 460):
        _draw_bolt_h(dr, bx, 218, 5)
        _draw_bolt_h(dr, bx, 386, 5)
    height = np.asarray(h_img, dtype=np.float32) / 255.0
    patina, brush, scratches = _brushed_metal_field(S, S, seed=510, horizontal=True, scratch_count=180)
    rgb, _, _ = _shade_height_metal(height, (124.0, 120.0, 102.0), patina, brush, scratches, grime_strength=0.30, bevel_strength=0.38)
    _save_rgba(out_path, rgb, None)


def build_ebo_npip2(out_path: Path) -> None:
    """512x512 spun/brushed dark anodized gunmetal pipe & structural conduit steel (`CM_eh`)."""
    S = 512
    patina, brush, scratches = _brushed_metal_field(S, S, seed=511, horizontal=True, scratch_count=220)
    height = np.clip(0.50 + 0.14 * patina + 0.10 * brush, 0.0, 1.0)
    rgb, _, _ = _shade_height_metal(height, (76.0, 82.0, 88.0), patina, brush, scratches, grime_strength=0.22, bevel_strength=0.28)
    _save_rgba(out_path, rgb, None)


def build_leh_greysmall(out_path: Path) -> None:
    """512x512 machined beveled slate-steel structural frame & cockpit window mullion trim."""
    S = 512
    h_img = Image.new("L", (S, S), 144)
    dr = ImageDraw.Draw(h_img)
    dr.rectangle([0, 0, S, 48], fill=168)
    dr.rectangle([0, 48, S, 76], fill=48)
    dr.rectangle([0, 76, S, 128], fill=184)
    dr.rectangle([0, 128, S, 152], fill=62)
    dr.rectangle([0, 152, S, 456], fill=146)
    dr.rectangle([216, 156, 232, 452], fill=82)
    dr.rectangle([0, 456, S, 484], fill=54)
    dr.rectangle([0, 484, S, S], fill=172)
    for bx in (56, 176, 304, 440):
        _draw_bolt_h(dr, bx, 102, 6)
    height = np.asarray(h_img, dtype=np.float32) / 255.0
    patina, brush, scratches = _brushed_metal_field(S, S, seed=512, horizontal=True, scratch_count=180)
    rgb, _, _ = _shade_height_metal(height, (112.0, 124.0, 128.0), patina, brush, scratches, grime_strength=0.26, bevel_strength=0.40)
    _save_rgba(out_path, rgb, None)


def build_leh_pipe04(out_path: Path) -> None:
    """512x512 vertical ribbed braided hydraulic flex-hose & dark steel conduit pipes."""
    S = 512
    yy, xx = np.mgrid[0:S, 0:S].astype(np.float32)
    # 16 crisp vertical corrugated hydraulic cables with subtle braided cross-weave
    phase_x = (xx / S) * math.tau * 16.0
    cyl = np.clip(np.sin(phase_x) * 0.5 + 0.5, 0.0, 1.0)
    # Vertical rib rings along each flex-hose
    ring = 0.5 + 0.5 * np.sin((yy / S) * math.tau * 22.0 + np.floor(xx / (S / 16.0)) * 1.3)
    height = np.clip(0.18 + 0.64 * (cyl ** 0.7) + 0.14 * ring * cyl, 0.0, 1.0)
    patina, brush, scratches = _brushed_metal_field(S, S, seed=513, horizontal=False, scratch_count=140)
    rgb, _, _ = _shade_height_metal(height, (56.0, 62.0, 74.0), patina, brush, scratches, grime_strength=0.35, bevel_strength=0.48, light_dir=(0.45, -0.20, 0.86))
    # Deeper dark shadow in lower half matching vanilla gradient
    v_fade = np.clip(1.08 - (yy / S) * 0.45, 0.48, 1.05)
    rgb *= v_fade[:, :, None]
    _save_rgba(out_path, rgb, None)


# ---------------------------------------------------------------------------
# 7. Exterior Cockpit Hull & Mandibles (`leh_ehawk02.png` — 1024x1024)
# ---------------------------------------------------------------------------

def build_leh_ehawk02(out_path: Path) -> None:
    """
    1024x1024 ILM studio-model quality weathered Corellian burnt-terracotta & titanium-gray
    durasteel exterior Ebon Hawk forward mandibles, dorsal sensor housing & recessed hull bay
    (exact 1:1 UV island alignment with `003EBOp` `Ship` mesh — zero brick-pattern look!).
    """
    S = 1024
    pat_r, br_r, sc_r = _brushed_metal_field(S, S, seed=601, horizontal=True, scratch_count=620)
    pat_g, br_g, sc_g = _brushed_metal_field(S, S, seed=602, horizontal=True, scratch_count=580)

    # Authentic asymmetric Star Wars spacecraft armor plating & mechanical greebling (NOT brick rows!)
    h_img = Image.new("L", (S, S), 140)
    dr = ImageDraw.Draw(h_img)
    rng = np.random.default_rng(609)

    def subdivide_hull_plates(x0: int, y0: int, x1: int, y1: int, depth: int = 0) -> None:
        w, h = x1 - x0, y1 - y0
        if depth >= 3 or (w < 92 and h < 68):
            pv = int(rng.integers(126, 166))
            dr.rectangle([x0 + 2, y0 + 2, x1 - 2, y1 - 2], fill=pv, outline=84, width=1)
            # Occasional subtle mechanical greeble detail (recessed maintenance port, vent louvers, clamp ribs)
            roll = float(rng.random())
            if w > 56 and h > 36 and roll < 0.38:
                gx0 = x0 + int(w * 0.16)
                gy0 = y0 + int(h * 0.22)
                gx1 = x1 - int(w * 0.16)
                gy1 = y1 - int(h * 0.22)
                dr.rectangle([gx0, gy0, gx1, gy1], fill=pv + 14 if roll < 0.2 else pv - 22, outline=72, width=1)
                if roll < 0.14 and gx1 - gx0 > 32:
                    for ly in range(gy0 + 4, gy1 - 3, 6):
                        dr.line([(gx0 + 4, ly), (gx1 - 4, ly)], fill=64, width=1)
            elif w > 48 and h > 26 and roll > 0.78:
                # Raised conduit rib running along hull plate
                my = (y0 + y1) // 2
                dr.rectangle([x0 + 8, my - 3, x1 - 8, my + 3], fill=178)
            return
        # Prefer splitting along the longer axis with slight randomness (organic starfighter panels!)
        split_v = (w > h * 1.35) or (h <= 76 and w > 96) or (w > 96 and h > 76 and rng.random() < 0.56)
        if split_v:
            sx = int(rng.integers(x0 + max(36, int(w * 0.28)), x1 - max(36, int(w * 0.28)) + 1))
            subdivide_hull_plates(x0, y0, sx, y1, depth + 1)
            subdivide_hull_plates(sx, y0, x1, y1, depth + 1)
        else:
            sy = int(rng.integers(y0 + max(26, int(h * 0.30)), y1 - max(26, int(h * 0.30)) + 1))
            subdivide_hull_plates(x0, y0, x1, sy, depth + 1)
            subdivide_hull_plates(x0, sy, x1, y1, depth + 1)

    # Irregular swept Corellian armor plates across both upper & lower mandible shells
    subdivide_hull_plates(0, 6, S, 314, 0)
    subdivide_hull_plates(0, 314, S, 624, 0)
    # Major diagonal/swept structural rib lines on forward mandibles (matching vanilla Ship contours!)
    for pts in [
        [(0, 74), (240, 12), (920, 12)],
        [(780, 10), (960, 152), (820, 308)],
        [(70, 326), (780, 326), (1016, 444)],
        [(84, 608), (850, 608), (1016, 520)],
    ]:
        dr.line(pts, fill=54, width=4)

    # Upper central light-grey machined hull cowling strip (y=120..236, x=0..798)
    dr.rectangle([0, 120, 798, 236], fill=166, outline=52, width=4)
    dr.rectangle([0, 126, 792, 146], fill=192)  # upper bevel lip
    dr.rectangle([0, 214, 792, 232], fill=124)  # lower shadowed bevel
    for bx in (154, 326, 424, 594, 742):
        dr.rectangle([bx, 124, bx + 8, 232], fill=58)
    for rx in (446, 520):
        _draw_bevel_rect_h(dr, (rx, 150, rx + 58, 208), 126, border_val=56, bw=4)
    # Recessed detail greebles on forward nose cowling
    for nx_g in (26, 92, 186, 258, 354, 624, 686):
        dr.rectangle([nx_g, 154, nx_g + 44, 202], fill=146, outline=74, width=2)

    # Middle light-grey beveled nose/sensor spine (y=414..558, x=204..1024)
    dr.polygon([(204, 486), (280, 414), (1024, 414), (1024, 558), (280, 558)], fill=174, outline=52)
    dr.polygon([(216, 486), (284, 422), (1020, 422), (1020, 440), (288, 440)], fill=198)
    for ry in (444, 468, 492, 516):
        dr.rectangle([344, ry, 926, ry + 12], fill=58)
        dr.rectangle([348, ry + 3, 922, ry + 9], fill=132)
    for sx in (642, 944):
        dr.rectangle([sx, 416, sx + 12, 556], fill=54)

    # Bottom-left angled intake bay (x=0..410, y=632..1024) & bottom-right recessed hull bay (x=410..1024, y=632..1024)
    dr.rectangle([0, 632, S, S], fill=136)
    dr.polygon([(0, 632), (288, 760), (288, 868), (0, 996)], fill=166, outline=52)
    for iy in (694, 722, 896, 924):
        dr.rectangle([18, iy, 168, iy + 12], fill=72)
    dr.polygon([(288, 760), (410, 760), (410, 880), (288, 868)], fill=28)
    _draw_bevel_rect_h(dr, (414, 632, 506, 1024), 178, border_val=56, bw=6)
    dr.rectangle([506, 676, 1024, 956], fill=34)
    for dy in range(74):
        v = int(52 + 128 * math.sin((dy + 0.5) / 74.0 * math.pi))
        dr.line([(556, 798 + dy), (1020, 798 + dy)], fill=v)
    dr.rectangle([506, 956, 1024, 1024], fill=172)

    height = np.asarray(h_img, dtype=np.float32) / 255.0
    rgb_red, _, _ = _shade_height_metal(
        height, (124.0, 62.0, 42.0), pat_r, br_r, sc_r, grime_strength=0.44, bevel_strength=0.46, drip_seed=611, wear_boost=1.30
    )
    rgb_gry, _, _ = _shade_height_metal(
        height, (138.0, 142.0, 146.0), pat_g, br_g, sc_g, grime_strength=0.36, bevel_strength=0.46, drip_seed=612, wear_boost=1.20
    )

    m_img = Image.new("L", (S, S), 0)
    mdr = ImageDraw.Draw(m_img)
    mdr.polygon([(0, 72), (220, 6), (950, 6), (1024, 156), (960, 298), (190, 314), (0, 236)], fill=255)
    mdr.polygon([(40, 316), (780, 314), (1024, 444), (1024, 540), (880, 622), (48, 622), (0, 470)], fill=255)
    mdr.rectangle([0, 118, 798, 238], fill=0)
    mdr.polygon([(202, 486), (278, 412), (1024, 412), (1024, 560), (278, 560)], fill=0)
    red_m = (np.asarray(m_img.filter(ImageFilter.GaussianBlur(radius=1.0)), dtype=np.float32) / 255.0)[:, :, None]

    # Atmospheric re-entry carbon scorch streaks & chipped paint exposing raw durasteel!
    yy, xx = np.mgrid[0:S, 0:S].astype(np.float32)
    scorch = np.clip((pat_r - 0.48) * 1.9, 0.0, 0.50)
    chip_m = np.clip((sc_r * 0.7 + np.clip(pat_g - 0.62, 0.0, 1.0) * 1.6), 0.0, 0.55) * red_m[:, :, 0]
    rgb = rgb_gry * (1.0 - red_m) + rgb_red * red_m
    rgb = rgb * (1.0 - chip_m[:, :, None]) + rgb_gry * chip_m[:, :, None]
    rgb *= (1.0 - scorch[:, :, None] * 0.42)
    # Deep shadow in recessed underside / intake bays
    bay_dark = ((yy > 678) & (yy < 796) & (xx > 506)) | ((yy > 872) & (yy < 952) & (xx > 506))
    rgb[bay_dark] *= 0.22
    intake_dark = (yy > 758) & (yy < 884) & (xx > 286) & (xx < 410)
    rgb[intake_dark] *= 0.14
    _save_rgba(out_path, rgb, None)


# ---------------------------------------------------------------------------
# 8. Alpha-Cutout Cargo Grate (`leh_net01.png`) & Sub-Deck Scaffolding (`ebo_scaf.png`)
# ---------------------------------------------------------------------------

def build_leh_net01(out_path: Path) -> None:
    """1024x1024 RGBA cargo/catwalk steel grate with twin crimson safety strips & crisp alpha cutouts."""
    S = 1024
    a_img = Image.new("L", (S, S), 0)
    adr = ImageDraw.Draw(a_img)
    h_img = Image.new("L", (S, S), 64)
    hdr = ImageDraw.Draw(h_img)

    # 8 vertical structural ribs + 13 horizontal cross-slats (exact 1:1 vanilla count!)
    v_xs = [52 + int(i * 126.5) for i in range(8)]
    h_ys = [52 + int(i * 76.5) for i in range(13)]
    for vx in v_xs:
        adr.rectangle([vx, 42, vx + 30, S - 42], fill=255)
        hdr.rectangle([vx, 42, vx + 30, S - 42], fill=174)
    for hy in h_ys:
        adr.rectangle([42, hy, S - 42, hy + 28], fill=255)
        hdr.rectangle([42, hy, S - 42, hy + 28], fill=192)
    # Perimeter bolted anchor shackles (exact vanilla positions)
    for sy in (52, 260, 502, 748, 944):
        for sx in (4, S - 44):
            adr.rectangle([sx, sy, sx + 40, sy + 44], fill=255)
            adr.rectangle([sx + 10, sy + 10, sx + 30, sy + 34], fill=0)
            hdr.rectangle([sx, sy, sx + 40, sy + 44], fill=162)
    for sy in (4, S - 44):
        sx = 486
        adr.rectangle([sx, sy, sx + 52, sy + 40], fill=255)
        adr.rectangle([sx + 12, sy + 10, sx + 40, sy + 30], fill=0)
        hdr.rectangle([sx, sy, sx + 52, sy + 40], fill=162)

    height = np.asarray(h_img, dtype=np.float32) / 255.0
    patina, brush, scratches = _brushed_metal_field(S, S, seed=701, horizontal=True, scratch_count=320)
    rgb, _, _ = _shade_height_metal(height, (118.0, 128.0, 124.0), patina, brush, scratches, grime_strength=0.35, bevel_strength=0.42)
    # Iconic twin industrial crimson-orange hazard paint stripes on rows 9 & 11
    for stripe_y in (h_ys[9], h_ys[11]):
        mask_s = np.zeros((S, S), dtype=np.float32)
        mask_s[stripe_y + 2 : stripe_y + 26, 52 : S - 52] = 1.0
        paint = np.array([196.0, 62.0, 32.0], dtype=np.float32) * (0.78 + 0.28 * patina[:, :, None])
        chip = np.clip((scratches + patina * 0.25 - 0.35) * 1.4, 0.0, 0.55)
        eff = mask_s * (1.0 - chip)
        rgb = rgb * (1.0 - eff[:, :, None]) + paint * eff[:, :, None]

    alpha = np.asarray(a_img, dtype=np.uint8)
    _save_rgba(out_path, rgb, alpha)


def build_ebo_scaf(out_path: Path) -> None:
    """1024x1024 RGBA punchthrough dark forged-iron structural girder & X-brace scaffolding lattice."""
    S = 1024
    a_img = Image.new("L", (S, S), 0)
    adr = ImageDraw.Draw(a_img)
    h_img = Image.new("L", (S, S), 72)
    hdr = ImageDraw.Draw(h_img)

    # Dense dark forged-iron girder truss matching vanilla's gritty Corellian gantry silhouette!
    step = 204
    for r in range(4):
        y0 = r * step
        y1 = min(S - 184, (r + 1) * step)
        for c in range(5):
            x0 = c * step
            x1 = min(S - 1, (c + 1) * step)
            # Outer heavy I-beam frame + secondary recessed flange
            for dr_t, val in ((adr, 255), (hdr, 192)):
                dr_t.rectangle([x0, y0, x1, y0 + 18], fill=val)
                dr_t.rectangle([x0, y1 - 14, x1, y1], fill=val)
                dr_t.rectangle([x0, y0, x0 + 18, y1], fill=val)
                dr_t.line([(x0 + 8, y0 + 8), (x1 - 8, y1 - 8)], fill=val, width=11)
                dr_t.line([(x1 - 8, y0 + 8), (x0 + 8, y1 - 8)], fill=val, width=11)
                mx, my = (x0 + x1) // 2, (y0 + y1) // 2
                dr_t.rectangle([mx - 18, my - 18, mx + 18, my + 18], fill=val)
            # Inner center rivet indentation on gusset plate & flange grooves
            hdr.line([(x0 + 4, y0 + 9), (x1 - 4, y0 + 9)], fill=124, width=3)
            mx, my = (x0 + x1) // 2, (y0 + y1) // 2
            _draw_bolt_h(hdr, mx - 8, my - 8, 3)
            _draw_bolt_h(hdr, mx + 8, my - 8, 3)
            _draw_bolt_h(hdr, mx - 8, my + 8, 3)
            _draw_bolt_h(hdr, mx + 8, my + 8, 3)
    # Bottom heavy structural I-beam base catwalk flange
    for dr_t, val in ((adr, 255), (hdr, 198)):
        dr_t.rectangle([0, S - 184, S, S - 148], fill=val)
        dr_t.rectangle([0, S - 40, S, S], fill=val)
        for x in range(0, S, 128):
            dr_t.rectangle([x, S - 184, x + 28, S], fill=val)
            if x + 128 <= S:
                dr_t.line([(x + 28, S - 148), (x + 128, S - 40)], fill=val, width=9)

    height = np.asarray(h_img, dtype=np.float32) / 255.0
    patina, brush, scratches = _brushed_metal_field(S, S, seed=702, horizontal=True, scratch_count=360)
    # Dark oiled forged iron / weathered gunmetal matching vanilla `ebo_scaf`!
    rgb, _, _ = _shade_height_metal(
        height, (46.0, 42.0, 38.0), patina, brush, scratches, grime_strength=0.45, bevel_strength=0.48, drip_seed=709, wear_boost=1.25
    )
    alpha = (np.asarray(a_img) > 127).astype(np.uint8) * 255
    _save_rgba(out_path, rgb, alpha)


# ---------------------------------------------------------------------------
# 9. Crisp Overhead Starship Light Fixtures (`leh_light01..05.png`) & Bunk (`lmi_bed01.png`)
# ---------------------------------------------------------------------------

def build_leh_lights(out_dir: Path) -> None:
    S = 512
    yy, xx = np.mgrid[0:S, 0:S].astype(np.float32)
    u = xx / float(S)
    v = yy / float(S)

    # leh_light01: Recessed horizontal linear corridor sconce lamp (bloom-safe frosted glow!)
    arr = np.zeros((S, S, 3), dtype=np.float32)
    # Dark brushed slate bezel top & bottom
    bezel = (np.abs(v - 0.5) > 0.24)
    arr[:] = np.array([38.0, 42.0, 54.0])
    dist_y = np.abs(v - 0.5) / 0.22
    dist_x = np.clip((np.abs(u - 0.5) - 0.28) / 0.22, 0.0, 1.0)
    glow = np.exp(-(dist_y ** 2) * 1.9 - (dist_x ** 2) * 2.4)
    arr += glow[:, :, None] * np.array([172.0, 178.0, 188.0])[None, None, :]
    # Subtle horizontal diffuser ribs
    rib = 0.94 + 0.06 * np.sin(v * math.tau * 28.0)
    arr *= rib[:, :, None]
    arr[bezel] *= 0.72
    _save_rgba(out_dir / "leh_light01.png", arr, None)

    # leh_light02: Louvered 9-tube ceiling fluorescent bank with metallic side tracks
    arr2 = np.full((S, S, 3), np.array([36.0, 40.0, 56.0], dtype=np.float32))
    in_x = (u > 0.14) & (u < 0.86)
    tube = np.clip(np.sin(v * math.tau * 9.0) * 0.5 + 0.5, 0.0, 1.0) ** 0.55
    x_fall = np.clip(1.0 - ((u - 0.5) / 0.38) ** 4.0, 0.0, 1.0)
    lit2 = (tube * x_fall) * in_x.astype(np.float32)
    arr2 += lit2[:, :, None] * np.array([174.0, 178.0, 192.0])[None, None, :]
    # Side metallic clamp rails
    rail = ((u > 0.08) & (u < 0.15)) | ((u > 0.85) & (u < 0.92))
    arr2[rail] = np.array([62.0, 68.0, 82.0])
    _save_rgba(out_dir / "leh_light02.png", arr2, None)

    # leh_light03: Iconic glowing cyan circular ceiling ring fixture + 4 radial light conduits
    pat, br, sc = _brushed_metal_field(S, S, seed=803, horizontal=True, scratch_count=120)
    rc = np.sqrt((u - 0.5) ** 2 + (v - 0.5) ** 2)
    h3 = np.clip(0.50 + 0.15 * pat - 0.25 * (np.abs(rc - 0.28) < 0.04).astype(np.float32), 0.0, 1.0)
    arr3, _, _ = _shade_height_metal(h3, (56.0, 68.0, 74.0), pat, br, sc, grime_strength=0.25, bevel_strength=0.35)
    ring_glow = np.exp(-(((rc - 0.28) / 0.032) ** 2))
    spoke_h = (rc > 0.28) & (np.abs(v - 0.5) < 0.035)
    spoke_v = (rc > 0.28) & (np.abs(u - 0.5) < 0.035)
    spoke_g = np.maximum(
        np.exp(-(((v - 0.5) / 0.025) ** 2)) * (rc > 0.26),
        np.exp(-(((u - 0.5) / 0.025) ** 2)) * (rc > 0.26),
    )
    g3 = np.clip(ring_glow + spoke_g, 0.0, 1.0)
    cyan_core = np.array([134.0, 208.0, 218.0], dtype=np.float32)
    cyan_halo = np.array([34.0, 154.0, 182.0], dtype=np.float32)
    halo3 = np.clip(np.exp(-(((rc - 0.28) / 0.085) ** 2)) * 0.55, 0.0, 0.65)
    arr3 = arr3 * (1.0 - g3[:, :, None] * 0.85) + cyan_core[None, None, :] * g3[:, :, None] + cyan_halo[None, None, :] * halo3[:, :, None]
    _save_rgba(out_dir / "leh_light03.png", arr3, None)

    # leh_light04: 2x2 frosted cool-blue illuminated ceiling panel with recessed ring bezels
    arr4 = np.full((S, S, 3), np.array([112.0, 152.0, 186.0], dtype=np.float32))
    for qy in (0.25, 0.75):
        for qx in (0.25, 0.75):
            rq = np.sqrt((u - qx) ** 2 + (v - qy) ** 2)
            glow_q = np.exp(-((rq / 0.22) ** 2))
            ring_q = np.exp(-(((rq - 0.16) / 0.015) ** 2))
            arr4 += glow_q[:, :, None] * np.array([84.0, 62.0, 32.0])[None, None, :]
            arr4 -= ring_q[:, :, None] * np.array([28.0, 24.0, 18.0])[None, None, :]
    # Crisp metallic cross-mullion grid
    mull = (u < 0.03) | (u > 0.97) | (v < 0.03) | (v > 0.97) | (np.abs(u - 0.5) < 0.025) | (np.abs(v - 0.5) < 0.025)
    arr4[mull] = np.array([64.0, 82.0, 102.0])
    _save_rgba(out_dir / "leh_light04.png", arr4, None)

    # leh_light05: Circular recessed overhead spotlight dome with segmented metallic bezel ring
    rc5 = np.sqrt((u - 0.5) ** 2 + (v - 0.5) ** 2)
    ang5 = np.arctan2(v - 0.5, u - 0.5)
    arr5 = np.full((S, S, 3), np.array([10.0, 12.0, 14.0], dtype=np.float32))
    bezel5 = (rc5 <= 0.49) & (rc5 >= 0.37)
    seg5 = 0.72 + 0.28 * np.sin(ang5 * 16.0)
    arr5[bezel5] = (np.array([78.0, 84.0, 92.0]) * seg5[bezel5, None])
    lens5 = rc5 < 0.38
    core5 = np.clip(1.0 - (rc5 / 0.38) ** 2.2, 0.0, 1.0)
    arr5[lens5] = (np.array([164.0, 168.0, 174.0]) + core5[lens5, None] * np.array([50.0, 48.0, 42.0]))
    _save_rgba(out_dir / "leh_light05.png", arr5, None)


def build_lmi_bed01(out_path: Path) -> None:
    """1024x1024 woven crew bunk pillows (top) & grey/suede-brown quilted blanket split (bottom)."""
    S = 1024
    yy, xx = np.mgrid[0:S, 0:S].astype(np.float32)
    weave = (np.sin(xx * 0.9) * np.sin(yy * 0.9)) * 0.04
    fold = _tileable_fbm(S, S, seed=820, octaves=5, base_grid=6)
    arr = np.zeros((S, S, 3), dtype=np.float32)

    # Top row (0..280): twin crisp woven ivory/cream pillows
    top = yy < 276
    p_shade = 0.82 + 0.18 * np.sin(np.clip(yy / 276.0, 0.0, 1.0) * math.pi)
    arr[top] = (np.array([196.0, 194.0, 188.0]) * (p_shade[top] * (0.90 + 0.14 * fold[top] + weave[top]))[:, None])
    # Center pillow seam & tan folded sheet cuff (y=276..372)
    cuff = (yy >= 276) & (yy < 368)
    arr[cuff] = (np.array([154.0, 144.0, 132.0]) * (0.86 + 0.18 * fold[cuff] + weave[cuff])[:, None])
    # Bottom-left cool grey blanket (x<512) & bottom-right warm suede-brown blanket (x>=512)
    bl = (yy >= 368) & (xx < 512)
    br = (yy >= 368) & (xx >= 512)
    arr[bl] = (np.array([148.0, 152.0, 156.0]) * (0.76 + 0.34 * fold[bl] + weave[bl])[:, None])
    arr[br] = (np.array([124.0, 98.0, 82.0]) * (0.72 + 0.38 * fold[br] + weave[br])[:, None])
    # Subtle seam lines
    arr[:, 508:516] *= 0.72
    arr[272:280, :] *= 0.70
    arr[364:372, :] *= 0.74
    _save_rgba(out_path, arr, None)


def main() -> int:
    ap = argparse.ArgumentParser(description="Build 4x Lore-Accurate Ebon Hawk Interior Metals, Hydraulics, Seats & Hull")
    ap.add_argument(
        "--out-dir",
        type=Path,
        default=Path(__file__).resolve().parents[2] / "pack" / "textures" / "overrides",
    )
    args = ap.parse_args()
    out = args.out_dir.resolve()
    out.mkdir(parents=True, exist_ok=True)

    print(f"Generating 4x Corellian industrial Ebon Hawk textures -> {out}")
    build_twin_bulkhead(out / "leh_wall01.png", (112.0, 124.0, 120.0), seed=101, with_alpha=True)
    build_twin_bulkhead(out / "ebo_ptch.png", (78.0, 80.0, 82.0), seed=102, with_alpha=False)
    build_deck_floor(out / "leh_floor05.png", (106.0, 110.0, 110.0), seed=103)
    build_deck_floor(out / "ebo_ptch2.png", (74.0, 76.0, 78.0), seed=104)
    build_corridor_4tier(out / "leh_blwall01.png", (106.0, 124.0, 128.0), seed=105, variant="blwall01", with_alpha=False)
    build_corridor_4tier(out / "leh_grwall01.png", (116.0, 122.0, 112.0), seed=106, variant="grwall01", with_alpha=True)
    build_corridor_4tier(out / "leh_blwall05.png", (108.0, 124.0, 128.0), seed=107, variant="blwall05", with_alpha=True)
    # Dedicated node-scoped flight-chair chassis overrides (zero wall-vent slits on headrests!)
    build_flight_chair_chassis(out / "ebop__cockpit_chair01__leh_blwall05.png", seed=191)
    build_flight_chair_chassis(out / "ebob__cockpit_chair08__leh_blwall05.png", seed=192)
    build_flight_chair_chassis(out / "ebob__cockpit_chair09__leh_blwall05.png", seed=193)
    build_leh_brwall03(out / "leh_brwall03.png")
    build_leh_blwall04(out / "leh_blwall04.png")
    # Global ebo_npip3 = oxidized bronze-iron pipe alloy; node-scoped ck_scush = stitched flight leather!
    build_ebo_npip3_alloy(out / "ebo_npip3.png")
    build_ebo_npip3_leather(out / "ebop__ck_scush__ebo_npip3.png")
    build_ebo_npip(out / "ebo_npip.png")
    build_ebo_npip2(out / "ebo_npip2.png")
    build_leh_greysmall(out / "leh_greysmall.png")
    build_leh_pipe04(out / "leh_pipe04.png")
    build_leh_ehawk02(out / "leh_ehawk02.png")
    build_leh_net01(out / "leh_net01.png")
    build_ebo_scaf(out / "ebo_scaf.png")
    build_leh_lights(out)
    build_lmi_bed01(out / "lmi_bed01.png")

    built = sorted(out.glob("*.png"))
    print(f"Done! {len(built)} total PNG overrides in {out}")
    for p in built:
        print(f"  {p.name:24s} ({p.stat().st_size / 1024:6.1f} KB)")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
