#!/usr/bin/env python3
"""
Project Redemption — SWTOR / KOTOR II Lore-Accurate Nar Shaddaa Asset Pipeline
(Python 3 + NumPy/PIL for 2D Textures; Blender 4.5 for High-Craft Clean-Room PBR `.glb` Props)

Generates:
  1. Clean-Room Procedural Nar Shaddaa Textures (`pack/textures/pr_nar_*.png`):
     - `pr_nar_skyline.png`       (4096x1280 seamless 360° 1x-wrap Hutt Space ecumenopolis + Nal Hutta)
     - `pr_nar_signs_atlas.png`   (2048x2048 2x2 canon Aurebesh holographic marquee atlas)
     - `pr_nar_vert_signs.png`    (1024x1024 4-strip vertical canon Aurebesh street banner atlas)
     - `pr_nar_traffic_lanes.png` (2048x512 seamless multi-lane Star Wars headlight/taillight ribbons)

  2. High-Craft Blender 4.5 Clean-Room PBR `.glb` Props (`pack/models/pr_nar_*.glb`, `extras.odyssey_z_up = true`):
     - `pr_nar_neon_marquee.glb`    (Cantilevered Hutt-Space Aurebesh holo-marquee with emitter housing)
     - `pr_nar_neon_pillar.glb`     (Architectural SWTOR holo-pylon with fluted column & dual holo-fins)
     - `pr_nar_shanty_awning.glb`   (Reclaimed corrugated durasteel + patched canvas canopy, caged lamp & cables)
     - `pr_nar_bounty_kiosk.glb`    (SWTOR armored Exchange bounty/HoloNet terminal with visor hood & holo-ring)
     - `pr_nar_vent_stack.glb`      (Industrial exhaust scrubber stack with fan blades, pipes, valve & gauge)
     - `pr_nar_speeder.glb`         (Sleek 3951 BBY Star Wars airspeeder, nose +Y, warm headlights & crimson exhaust)
     - `pr_nar_holo_billboard.glb`  (NEW: Towering cantilevered truss holographic street billboard)
     - `pr_nar_cable_arch.glb`      (NEW: Overhead reclaimed utility gantry, catenary cables & caged work-lanterns)
     - `pr_nar_reclaimed_stall.glb` (NEW: Lived-in reclaimed street-vendor salvage stall, fuel drums & cargo stack)

Usage:
  # Textures only (fast pure Python 3 + NumPy, no Blender required):
  python tools/assets/build_nar_shaddaa_assets.py --textures-only --pack-dir pack

  # Full build or models only (Blender 4.5):
  blender -b --python tools/assets/build_nar_shaddaa_assets.py -- --pack-dir pack
  blender -b --python tools/assets/build_nar_shaddaa_assets.py -- --models-only --pack-dir pack
"""

from __future__ import annotations

import argparse
import json
import math
import struct
import sys
import tempfile
import zlib
from pathlib import Path

import numpy as np


# ---------------------------------------------------------------------------
# Fast Pure-NumPy PNG Writer (Works Identically in Python 3 & Blender 4.5)
# ---------------------------------------------------------------------------

def _png_chunk(tag: bytes, data: bytes) -> bytes:
    crc = zlib.crc32(tag + data) & 0xFFFFFFFF
    return struct.pack(">I", len(data)) + tag + data + struct.pack(">I", crc)


def save_png(path: Path, arr: np.ndarray, compress_level: int = 6) -> None:
    """Writes float32 [0..1] or uint8 (H, W, 3|4) array to PNG."""
    path.parent.mkdir(parents=True, exist_ok=True)
    if arr.dtype != np.uint8:
        arr_u8 = np.clip(np.rint(arr * 255.0), 0, 255).astype(np.uint8)
    else:
        arr_u8 = arr
    h, w, c = arr_u8.shape
    assert c in (3, 4), f"expected 3 or 4 channels, got {c}"
    color_type = 6 if c == 4 else 2
    raw = np.concatenate(
        [np.zeros((h, 1), dtype=np.uint8), arr_u8.reshape(h, w * c)],
        axis=1,
    ).tobytes()
    ihdr = struct.pack(">IIBBBBB", w, h, 8, color_type, 0, 0, 0)
    idat = zlib.compress(raw, level=compress_level)
    with path.open("wb") as f:
        f.write(b"\x89PNG\r\n\x1a\n")
        f.write(_png_chunk(b"IHDR", ihdr))
        f.write(_png_chunk(b"IDAT", idat))
        f.write(_png_chunk(b"IEND", b""))


# ---------------------------------------------------------------------------
# Vectorized Noise, Normal Map & Box-Blur Helpers
# ---------------------------------------------------------------------------

def _fbm(h: int, w: int, seed: int, octaves: int = 5, base_div: int = 64, tile_x: bool = True) -> np.ndarray:
    out = np.zeros((h, w), dtype=np.float32)
    amp = 0.5
    norm = 0.0
    rng = np.random.default_rng(seed)
    ys_lin = np.linspace(0.0, 1.0, h, endpoint=False, dtype=np.float32)
    xs_lin = np.linspace(0.0, 1.0, w, endpoint=False, dtype=np.float32)
    for oct_i in range(octaves):
        step = max(2, base_div >> oct_i)
        gh = max(2, h // step)
        gw = max(2, w // step)
        grid = rng.random((gh, gw), dtype=np.float32)
        ys = ys_lin * gh
        xs = xs_lin * gw
        y0 = np.floor(ys).astype(np.int32) % gh
        x0 = np.floor(xs).astype(np.int32) % gw
        y1 = (y0 + 1) % gh
        x1 = (x0 + 1) % gw if tile_x else np.minimum(x0 + 1, gw - 1)
        fy = (ys - np.floor(ys))[:, None]
        fx = (xs - np.floor(xs))[None, :]
        fy = fy * fy * (3.0 - 2.0 * fy)
        fx = fx * fx * (3.0 - 2.0 * fx)
        v00 = grid[y0[:, None], x0[None, :]]
        v10 = grid[y0[:, None], x1[None, :]]
        v01 = grid[y1[:, None], x0[None, :]]
        v11 = grid[y1[:, None], x1[None, :]]
        out += ((v00 * (1.0 - fx) + v10 * fx) * (1.0 - fy) + (v01 * (1.0 - fx) + v11 * fx) * fy) * amp
        norm += amp
        amp *= 0.52
    return out / max(norm, 1e-6)


def _separable_blur(img: np.ndarray, radius: int, wrap_x: bool = False) -> np.ndarray:
    """Fast vectorized separable box blur (2 passes approximates Gaussian)."""
    if radius <= 0:
        return img
    k = 2 * radius + 1
    out = img.astype(np.float32, copy=True)
    for _ in range(2):
        # Horizontal pass
        if wrap_x:
            pad_x = np.concatenate([out[:, -radius:], out, out[:, :radius]], axis=1)
        else:
            pad_x = np.pad(out, ((0, 0), (radius, radius)) + ((0, 0),) * (out.ndim - 2), mode="edge")
        cs = np.cumsum(pad_x, axis=1, dtype=np.float64)
        cs = np.concatenate([np.zeros_like(cs[:, :1]), cs], axis=1)
        out = ((cs[:, k:] - cs[:, :-k]) / float(k)).astype(np.float32)
        # Vertical pass
        pad_y = np.pad(out, ((radius, radius), (0, 0)) + ((0, 0),) * (out.ndim - 2), mode="edge")
        cs = np.cumsum(pad_y, axis=0, dtype=np.float64)
        cs = np.concatenate([np.zeros_like(cs[:1, :]), cs], axis=0)
        out = ((cs[k:, :] - cs[:-k, :]) / float(k)).astype(np.float32)
    return out


def height_to_normal(height: np.ndarray, strength: float = 2.8) -> np.ndarray:
    gx = (np.roll(height, -1, axis=1) - np.roll(height, 1, axis=1)) * 0.5 * strength
    gy = (np.roll(height, -1, axis=0) - np.roll(height, 1, axis=0)) * 0.5 * strength
    nx, ny, nz = -gx, -gy, np.ones_like(height)
    inv = 1.0 / np.sqrt(nx * nx + ny * ny + nz * nz + 1e-8)
    return np.clip(
        np.stack([nx * inv * 0.5 + 0.5, ny * inv * 0.5 + 0.5, nz * inv * 0.5 + 0.5], axis=-1),
        0.0,
        1.0,
    ).astype(np.float32)


# ---------------------------------------------------------------------------
# Canon Star Wars Aurebesh Vector Font (Clean-Room Geometric Strokes, A-Z, 0-9)
# Coordinates in glyph box: x in [0, 1] left->right, y in [0, 1] bottom->top.
# ---------------------------------------------------------------------------

CANON_AUREBESH: dict[str, list[tuple[tuple[float, float], tuple[float, float]]]] = {
    # Aurek: iconic right-pointing wedge with open left jaws
    "A": [((0.12, 0.88), (0.36, 0.88)), ((0.36, 0.88), (0.88, 0.50)), ((0.88, 0.50), (0.36, 0.12)), ((0.12, 0.12), (0.36, 0.12)), ((0.12, 0.88), (0.28, 0.64)), ((0.12, 0.12), (0.28, 0.36))],
    # Besh: trapezoidal frame with angled left wall and recessed top-left notch
    "B": [((0.14, 0.14), (0.86, 0.14)), ((0.86, 0.14), (0.86, 0.86)), ((0.46, 0.86), (0.86, 0.86)), ((0.14, 0.14), (0.34, 0.68)), ((0.34, 0.68), (0.64, 0.56))],
    # Cresh: top horizontal roof curving/angling into a diagonal lower wing
    "C": [((0.14, 0.86), (0.86, 0.86)), ((0.86, 0.86), (0.56, 0.52)), ((0.56, 0.52), (0.14, 0.14)), ((0.14, 0.14), (0.46, 0.14))],
    # Dorn: steep top-left to top-right hook dropping vertically on right with bottom-left spur
    "D": [((0.14, 0.72), (0.84, 0.88)), ((0.84, 0.88), (0.84, 0.12)), ((0.56, 0.12), (0.84, 0.12)), ((0.18, 0.24), (0.44, 0.42))],
    # Esk: vertical left spine, diagonal slash up-right, and upper-right foot
    "E": [((0.16, 0.88), (0.16, 0.12)), ((0.16, 0.12), (0.86, 0.86)), ((0.16, 0.12), (0.84, 0.12)), ((0.58, 0.86), (0.86, 0.86))],
    # Forn: heavy top bar, diagonal left descent, mid horizontal bridge and lower vertical leg
    "F": [((0.12, 0.86), (0.88, 0.86)), ((0.88, 0.86), (0.22, 0.48)), ((0.22, 0.48), (0.80, 0.48)), ((0.80, 0.48), (0.80, 0.12)), ((0.18, 0.12), (0.18, 0.32))],
    # Grek: wide angular U with outer corner spurs
    "G": [((0.16, 0.86), (0.16, 0.26)), ((0.16, 0.26), (0.46, 0.12)), ((0.46, 0.12), (0.84, 0.12)), ((0.84, 0.12), (0.84, 0.86)), ((0.56, 0.86), (0.84, 0.86))],
    # Herf: twin heavy horizontal rails bridged by crisp twin vertical struts
    "H": [((0.12, 0.86), (0.88, 0.86)), ((0.12, 0.14), (0.88, 0.14)), ((0.30, 0.86), (0.30, 0.14)), ((0.70, 0.86), (0.70, 0.14))],
    # Isk: sharp vertical monolith with angled top-right flag
    "I": [((0.46, 0.12), (0.46, 0.88)), ((0.46, 0.88), (0.74, 0.72)), ((0.30, 0.12), (0.64, 0.12))],
    # Jenth: sweeping angled V-hook opening upward-left
    "J": [((0.16, 0.84), (0.44, 0.14)), ((0.44, 0.14), (0.86, 0.14)), ((0.86, 0.14), (0.86, 0.78)), ((0.64, 0.88), (0.86, 0.78))],
    # Krill: squared C with lower horizontal tongue
    "K": [((0.84, 0.86), (0.16, 0.86)), ((0.16, 0.86), (0.16, 0.14)), ((0.16, 0.14), (0.84, 0.14)), ((0.84, 0.14), (0.84, 0.44)), ((0.48, 0.44), (0.84, 0.44))],
    # Leth: tall vertical stem with right-pointing bottom foot and angled crown
    "L": [((0.24, 0.88), (0.24, 0.14)), ((0.24, 0.14), (0.86, 0.14)), ((0.24, 0.88), (0.58, 0.74)), ((0.56, 0.46), (0.86, 0.14))],
    # Mern: vertical left mast dropping diagonally to a peaked lower-right triangle
    "M": [((0.16, 0.88), (0.16, 0.12)), ((0.16, 0.88), (0.86, 0.14)), ((0.16, 0.14), (0.86, 0.14)), ((0.56, 0.46), (0.86, 0.86))],
    # Nern: diagonal stroke with opposing top-right and bottom-left wings
    "N": [((0.16, 0.86), (0.84, 0.14)), ((0.16, 0.86), (0.16, 0.48)), ((0.48, 0.86), (0.86, 0.86)), ((0.86, 0.86), (0.86, 0.14))],
    # Osk: crisp upward chevron over grounded base bar (iconic Osk)
    "O": [((0.14, 0.36), (0.50, 0.88)), ((0.50, 0.88), (0.86, 0.36)), ((0.14, 0.14), (0.86, 0.14))],
    # Peth: squared top-left corner with inner diagonal leg
    "P": [((0.16, 0.14), (0.16, 0.86)), ((0.16, 0.86), (0.86, 0.86)), ((0.86, 0.86), (0.86, 0.56)), ((0.46, 0.54), (0.84, 0.14))],
    # Qek: angular frame with diagonal central brace
    "Q": [((0.16, 0.86), (0.84, 0.86)), ((0.16, 0.86), (0.16, 0.14)), ((0.84, 0.86), (0.84, 0.14)), ((0.16, 0.14), (0.84, 0.52))],
    # Resh: horizontal top roof, vertical left leg, and recessed bottom-right claw
    "R": [((0.14, 0.86), (0.84, 0.86)), ((0.16, 0.86), (0.16, 0.14)), ((0.16, 0.50), (0.58, 0.50)), ((0.58, 0.50), (0.86, 0.14))],
    # Senth: tall right spine with sharp left-pointing triangular beak
    "S": [((0.82, 0.88), (0.82, 0.12)), ((0.82, 0.88), (0.16, 0.50)), ((0.16, 0.50), (0.82, 0.30)), ((0.38, 0.12), (0.82, 0.12))],
    # Trill: broad top bar with centered vertical leg and lower left hook
    "T": [((0.12, 0.86), (0.88, 0.86)), ((0.54, 0.86), (0.54, 0.14)), ((0.20, 0.14), (0.54, 0.14)), ((0.20, 0.14), (0.20, 0.38))],
    # Usk: deep U-cup with angled left rim and tall right mast
    "U": [((0.16, 0.82), (0.16, 0.14)), ((0.16, 0.14), (0.84, 0.14)), ((0.84, 0.14), (0.84, 0.88)), ((0.16, 0.82), (0.44, 0.68))],
    # Vev: angled twin parallel legs rising to sharp peak
    "V": [((0.16, 0.14), (0.44, 0.88)), ((0.44, 0.88), (0.84, 0.88)), ((0.84, 0.88), (0.58, 0.14)), ((0.32, 0.44), (0.72, 0.44))],
    # Wesk: inverted U / arch with horizontal bottom spurs
    "W": [((0.16, 0.14), (0.16, 0.86)), ((0.16, 0.86), (0.84, 0.86)), ((0.84, 0.86), (0.84, 0.14)), ((0.36, 0.52), (0.64, 0.52))],
    # Xesh: sharp triangle delta with vertical interior bisector
    "X": [((0.14, 0.14), (0.50, 0.88)), ((0.50, 0.88), (0.86, 0.14)), ((0.14, 0.14), (0.86, 0.14)), ((0.50, 0.88), (0.50, 0.14))],
    # Yirt: twin upper horns dropping to horizontal base rail
    "Y": [((0.16, 0.88), (0.44, 0.46)), ((0.84, 0.88), (0.56, 0.46)), ((0.50, 0.48), (0.50, 0.14)), ((0.20, 0.14), (0.80, 0.14))],
    # Zerek: bold Star Wars Z with chamfered corners
    "Z": [((0.14, 0.86), (0.86, 0.86)), ((0.86, 0.86), (0.14, 0.14)), ((0.14, 0.14), (0.86, 0.14)), ((0.14, 0.66), (0.14, 0.86))],
    # Numerals & punctuation
    "0": [((0.20, 0.16), (0.80, 0.16)), ((0.20, 0.84), (0.80, 0.84)), ((0.20, 0.16), (0.20, 0.84)), ((0.80, 0.16), (0.80, 0.84)), ((0.24, 0.50), (0.76, 0.50))],
    "1": [((0.50, 0.14), (0.50, 0.86)), ((0.32, 0.70), (0.50, 0.86)), ((0.30, 0.14), (0.70, 0.14))],
    "3": [((0.18, 0.86), (0.82, 0.86)), ((0.82, 0.86), (0.82, 0.14)), ((0.18, 0.14), (0.82, 0.14)), ((0.38, 0.50), (0.82, 0.50))],
    "•": [((0.36, 0.50), (0.50, 0.64)), ((0.50, 0.64), (0.64, 0.50)), ((0.64, 0.50), (0.50, 0.36)), ((0.50, 0.36), (0.36, 0.50))],
    "-": [((0.22, 0.50), (0.78, 0.50))],
}


def _draw_segment_sdf_px(
    canvas: np.ndarray,
    px: np.ndarray,
    py: np.ndarray,
    p0: tuple[float, float],
    p1: tuple[float, float],
    half_w_px: float,
    aa_px: float = 1.35,
) -> None:
    vx, vy = p1[0] - p0[0], p1[1] - p0[1]
    l2 = vx * vx + vy * vy + 1e-8
    t = np.clip(((px - p0[0]) * vx + (py - p0[1]) * vy) / l2, 0.0, 1.0)
    dx = px - (p0[0] + t * vx)
    dy = py - (p0[1] + t * vy)
    d = np.sqrt(dx * dx + dy * dy)
    val = np.clip((half_w_px + aa_px - d) / max(2.0 * aa_px, 1e-4), 0.0, 1.0)
    np.maximum(canvas, val, out=canvas)


def render_aurebesh_text(
    h: int,
    w: int,
    text: str,
    x0: float,
    x1: float,
    y0: float,
    y1: float,
    stroke_frac: float = 0.085,
    vertical: bool = False,
) -> np.ndarray:
    """
    Renders crisp anti-aliased canon Aurebesh text with isotropic pixel-space strokes.
    Coordinates x in [0,1] left->right, y in [0,1] bottom->top.
    """
    canvas = np.zeros((h, w), dtype=np.float32)
    chars = list(text.upper())
    n = max(len(chars), 1)
    px0 = max(0, int(math.floor(x0 * w)) - 8)
    px1 = min(w, int(math.ceil(x1 * w)) + 8)
    py0 = max(0, int(math.floor((1.0 - y1) * h)) - 8)
    py1 = min(h, int(math.ceil((1.0 - y0) * h)) + 8)
    if px1 <= px0 or py1 <= py0:
        return canvas

    yy_sub, xx_sub = np.mgrid[py0:py1, px0:px1].astype(np.float32)
    px_g = xx_sub + 0.5
    py_g = (float(h) - 0.5) - yy_sub  # isotropic pixel Y increasing upward
    sub = np.zeros((py1 - py0, px1 - px0), dtype=np.float32)

    if not vertical:
        cell_w_px = (x1 - x0) * float(w) / n
        cell_h_px = (y1 - y0) * float(h)
        half_w_px = max(1.4, min(cell_w_px, cell_h_px) * stroke_frac)
        for i, ch in enumerate(chars):
            segs = CANON_AUREBESH.get(ch)
            if not segs:
                continue
            bx0 = (x0 * w) + i * cell_w_px + cell_w_px * 0.11
            bx1 = (x0 * w) + (i + 1) * cell_w_px - cell_w_px * 0.11
            by0, by1 = y0 * h, y1 * h
            for (ax, ay), (bx, by) in segs:
                p0 = (bx0 + ax * (bx1 - bx0), by0 + ay * (by1 - by0))
                p1 = (bx0 + bx * (bx1 - bx0), by0 + by * (by1 - by0))
                _draw_segment_sdf_px(sub, px_g, py_g, p0, p1, half_w_px)
    else:
        cell_w_px = (x1 - x0) * float(w)
        cell_h_px = (y1 - y0) * float(h) / n
        # Fit each vertical glyph nicely inside a balanced square-ish box inside its slot
        g_size = min(cell_w_px * 0.88, cell_h_px * 0.84)
        half_w_px = max(1.5, g_size * stroke_frac)
        cx_px = 0.5 * (x0 + x1) * float(w)
        for i, ch in enumerate(chars):
            segs = CANON_AUREBESH.get(ch)
            if not segs:
                continue
            cy_px = (y1 * h) - (i + 0.5) * cell_h_px
            bx0, bx1 = cx_px - g_size * 0.5, cx_px + g_size * 0.5
            by0, by1 = cy_px - g_size * 0.5, cy_px + g_size * 0.5
            for (ax, ay), (bx, by) in segs:
                p0 = (bx0 + ax * (bx1 - bx0), by0 + ay * (by1 - by0))
                p1 = (bx0 + bx * (bx1 - bx0), by0 + by * (by1 - by0))
                _draw_segment_sdf_px(sub, px_g, py_g, p0, p1, half_w_px)

    canvas[py0:py1, px0:px1] = sub
    return canvas


# ---------------------------------------------------------------------------
# 1. Lore-Accurate 360° SWTOR/KOTOR II Nar Shaddaa Skyline Panorama (4096x1280)
# ---------------------------------------------------------------------------

def generate_nar_skyline(tex_dir: Path) -> None:
    """
    4096x1280 seamless 1x-wrap 360° Nar Shaddaa Hutt-Space ecumenopolis panorama.
    Square texel aspect (4096/1280 = 3.20) matches `build_nar_skybox_geometry` cylinder band
    so Nal Hutta is a 100% geometric sphere and all towers have crisp 1:1 proportions.
    NO neon magenta/cyan flooding the skybox — authentic polluted amber-ochre smog, bruised
    slate-amber dusk, dark hazy zenith, towering 3D-shaded Star Wars megastructures, and
    looming gas-swamp Nal Hutta!
    """
    W, H = 4096, 1280
    v_top = (np.arange(H, dtype=np.float32) + 0.5) / float(H)  # 0=zenith, 1=nadir
    v_up = 1.0 - v_top                                         # 1=zenith, 0=nadir
    u_row = (np.arange(W, dtype=np.float32) + 0.5) / float(W)

    # Multi-scale tileable atmospheric smog & cloud noise
    cloud_lg = _fbm(H, W, 3011, octaves=5, base_div=96, tile_x=True)
    cloud_md = _fbm(H, W, 3023, octaves=5, base_div=48, tile_x=True)
    cloud_fn = _fbm(H, W, 3041, octaves=4, base_div=20, tile_x=True)

    # Atmospheric gradient (calibrated to @lore-lighting Nar Shaddaa fog [0.18, 0.14, 0.11]):
    #   zenith (#0c0e16) -> bruised twilight slate (#1c181d) -> dusty bronze dusk (#3c2a1f)
    #   -> warm polluted amber-ochre smog deck (#684324) -> chasm copper haze (#2e231c)
    zenith_c = np.array([0.047, 0.055, 0.088], dtype=np.float32)
    twilight_c = np.array([0.115, 0.098, 0.118], dtype=np.float32)
    bronze_c = np.array([0.255, 0.175, 0.125], dtype=np.float32)
    ochre_c = np.array([0.415, 0.268, 0.148], dtype=np.float32)
    chasm_c = np.array([0.180, 0.140, 0.110], dtype=np.float32)

    img = np.zeros((H, W, 3), dtype=np.float32)
    # Smooth vertical stops (v_up = 0.518 is 0° horizon)
    stops_v = np.array([0.00, 0.14, 0.34, 0.50, 0.64, 0.80, 1.00], dtype=np.float32)
    stops_c = np.array([
        chasm_c,
        chasm_c * 1.08 + ochre_c * 0.12,
        ochre_c * 0.88 + bronze_c * 0.12,
        ochre_c * 0.65 + bronze_c * 0.35,
        bronze_c * 0.70 + twilight_c * 0.30,
        twilight_c * 0.65 + zenith_c * 0.35,
        zenith_c,
    ], dtype=np.float32)
    for ch in range(3):
        col_1d = np.interp(v_up, stops_v, stops_c[:, ch]).astype(np.float32)
        img[:, :, ch] = col_1d[:, None]

    # Layered swirling polluted dusk cloud strata lit from below by Nar Shaddaa's warm undercity
    cloud_density = np.clip((cloud_lg * 0.60 + cloud_md * 0.28 + cloud_fn * 0.12 - 0.36) * 2.1, 0.0, 1.0)
    # Under-lit amber-ochre cloud bellies around v_up 0.42..0.76
    underlit_band = np.exp(-((v_up[:, None] - 0.56) / 0.19) ** 2)
    cloud_lit_c = np.array([0.48, 0.30, 0.16], dtype=np.float32)
    cloud_dark_c = np.array([0.11, 0.09, 0.10], dtype=np.float32)
    # Cloud tops darken slightly while cloud bottoms glow warmly from city light pollution
    cloud_grad = np.clip((cloud_md - 0.42) * 2.2, 0.0, 1.0)
    c_rgb = cloud_dark_c * (1.0 - cloud_grad[:, :, None]) + cloud_lit_c * (cloud_grad[:, :, None] * (0.35 + 0.65 * underlit_band[:, :, None]))
    cloud_alpha = cloud_density * (0.42 * np.exp(-((v_up[:, None] - 0.62) / 0.24) ** 2) + 0.15)
    img = img * (1.0 - cloud_alpha[:, :, None]) + c_rgb * cloud_alpha[:, :, None]

    # Subtle high-altitude stars peeking ONLY through clear dark zenith gaps (v_up > 0.78)
    rng = np.random.default_rng(3951)
    n_stars = 420
    sx = rng.integers(0, W, size=n_stars)
    sy = rng.integers(0, int(H * 0.24), size=n_stars)
    sb = rng.uniform(0.28, 0.72, size=n_stars).astype(np.float32)
    for x_s, y_s, b_s in zip(sx, sy, sb):
        vis = float(np.clip((v_up[y_s] - 0.76) / 0.18, 0.0, 1.0)) * float(1.0 - 0.75 * cloud_density[y_s, x_s])
        if vis > 0.05:
            img[y_s, x_s] = np.minimum(1.0, img[y_s, x_s] + np.array([0.85, 0.88, 0.96], dtype=np.float32) * (b_s * vis))

    # Faint warm-tungsten distant vertical atmospheric searchlights / docking beacons sweeping upward
    for sl_u, sl_tilt, sl_w, sl_str in [
        (0.12, 0.09, 0.008, 0.085),
        (0.29, -0.07, 0.010, 0.075),
        (0.56, 0.08, 0.009, 0.090),
        (0.74, -0.06, 0.011, 0.075),
        (0.89, 0.05, 0.008, 0.080),
    ]:
        # Only evaluate vertical band v_up in [0.42, 0.90]
        y_hi = int(H * 0.10)
        y_lo = int(H * 0.58)
        vy = v_up[y_hi:y_lo, None]
        du_sl = ((u_row[None, :] - sl_u - (vy - 0.45) * sl_tilt + 0.5) % 1.0) - 0.5
        cone_w = sl_w * (0.4 + 2.6 * np.clip(vy - 0.42, 0.0, 0.5))
        beam = np.exp(-((du_sl / cone_w) ** 2)) * np.clip((vy - 0.42) / 0.12, 0.0, 1.0) * np.clip((0.90 - vy) / 0.35, 0.0, 1.0)
        beam *= (0.65 + 0.35 * cloud_md[y_hi:y_lo, :])
        img[y_hi:y_lo, :, :] += np.array([0.85, 0.62, 0.34], dtype=np.float32)[None, None, :] * (beam[:, :, None] * sl_str)

    # -----------------------------------------------------------------------
    # Looming Gas-Swamp NAL HUTTA (Single Crisp Planet in Upper Dusk Sky!)
    # Placed at u = 0.455 (~164° azimuth), v_top = 0.225 (elevation ~+25°), radius = 148 px
    # Square-texel cylinder guarantees 100% circular sphere in 3D!
    # -----------------------------------------------------------------------
    pcx = int(W * 0.455)
    pcy = int(H * 0.225)
    pr = 148.0
    pad_p = int(pr * 1.45)
    y0_p = max(0, pcy - pad_p)
    y1_p = min(H, pcy + pad_p)
    x0_p = max(0, pcx - pad_p)
    x1_p = min(W, pcx + pad_p)

    py_grid, px_grid = np.mgrid[y0_p:y1_p, x0_p:x1_p].astype(np.float32)
    nx = (px_grid - pcx) / pr
    ny = -(py_grid - pcy) / pr  # +Y is up
    r2 = nx * nx + ny * ny
    r = np.sqrt(np.maximum(r2, 1e-8))
    nz = np.sqrt(np.clip(1.0 - r2, 0.0, 1.0))

    # Spherical surface coordinates for turbulent Nal Hutta cloud bands & bog continents
    lat = np.arcsin(np.clip(ny, -1.0, 1.0))
    lon = np.arctan2(nx, np.maximum(nz, 1e-4))
    # High-detail planet noise sampled from wrapped spherical coordinates
    pn_h, pn_w = 512, 512
    p_n1 = _fbm(pn_h, pn_w, 881, octaves=6, base_div=64, tile_x=True)
    p_n2 = _fbm(pn_h, pn_w, 887, octaves=5, base_div=32, tile_x=True)
    su = ((lon / math.tau + 0.5) * pn_w).astype(np.int32) % pn_w
    sv = np.clip(((lat / math.pi + 0.5) * pn_h).astype(np.int32), 0, pn_h - 1)
    warp1 = p_n1[sv, su]
    warp2 = p_n2[sv, su]
    # Domain-warped swirl lookup
    su2 = ((su + (warp1 - 0.5) * 95.0).astype(np.int32)) % pn_w
    sv2 = np.clip((sv + (warp2 - 0.5) * 42.0).astype(np.int32), 0, pn_h - 1)
    swirl = p_n1[sv2, su2]
    fine_swirl = p_n2[sv2, su2]

    # Zonal sulfurous gas-swamp bands + 2 swirling storm eyes
    band_phase = lat * 9.5 + (swirl - 0.5) * 3.4 + (fine_swirl - 0.5) * 1.1
    bands = 0.5 + 0.5 * np.sin(band_phase)
    storm1 = np.exp(-(((lat - 0.24) / 0.14) ** 2 + ((lon + 0.28) / 0.24) ** 2))
    storm2 = np.exp(-(((lat + 0.34) / 0.10) ** 2 + ((lon - 0.32) / 0.18) ** 2))

    # Authentic Hutt homeworld palette: swampy golden-olive, sulfurous ochre, murky bog-brown
    c_bog = np.array([0.30, 0.28, 0.16], dtype=np.float32)
    c_olive = np.array([0.55, 0.49, 0.27], dtype=np.float32)
    c_ochre = np.array([0.74, 0.57, 0.32], dtype=np.float32)
    c_cloud = np.array([0.84, 0.72, 0.46], dtype=np.float32)

    p_alb = c_bog * (1.0 - bands[:, :, None]) + c_olive * bands[:, :, None]
    p_alb = p_alb * (1.0 - 0.58 * swirl[:, :, None]) + c_ochre * (0.58 * swirl[:, :, None])
    storm_m = np.clip((storm1 * 0.75 + storm2 * 0.55) * (0.5 + 0.5 * fine_swirl), 0.0, 1.0)
    p_alb = p_alb * (1.0 - storm_m[:, :, None]) + c_cloud * storm_m[:, :, None]

    # Dramatic deep gibbous-crescent terminator + warm atmospheric scattering + limb glow
    ldir = np.array([0.76, 0.30, 0.58], dtype=np.float32)
    ldir /= np.linalg.norm(ldir)
    ndotl = nx * ldir[0] + ny * ldir[1] + nz * ldir[2]
    lit_term = np.clip((ndotl + 0.06) / 1.06, 0.0, 1.0) ** 0.88
    term_scatter = np.exp(-((ndotl - 0.02) / 0.14) ** 2)[:, :, None] * np.array([0.30, 0.15, 0.05], dtype=np.float32)[None, None, :]
    limb_fres = (np.clip(1.0 - nz, 0.0, 1.0) ** 2.6) * np.clip((ndotl + 0.18) / 1.18, 0.0, 1.0)
    limb_col = np.array([0.55, 0.42, 0.21], dtype=np.float32)[None, None, :] * (limb_fres[:, :, None] * 0.65)

    bg_patch = img[y0_p:y1_p, x0_p:x1_p, :]
    # Physically accurate atmospheric scattering: Nar Shaddaa's foreground haze sits IN FRONT of
    # Nal Hutta, so the unlit night crescent fades seamlessly into the local sky haze (NEVER a dark sticker!)
    p_shaded = p_alb * (lit_term[:, :, None] * 0.96) + term_scatter * 0.72 + limb_col
    atmo_trans = np.clip(0.74 - 0.24 * cloud_density[y0_p:y1_p, x0_p:x1_p], 0.42, 0.78)
    p_comp = np.clip(bg_patch * (0.94 - 0.14 * lit_term[:, :, None]) + p_shaded * atmo_trans[:, :, None], 0.0, 0.96)

    # Soft outer atmospheric halo around sunlit limb
    halo_ring = np.exp(-((np.maximum(r - 1.0, 0.0)) / 0.095) ** 2) * np.clip((nx * ldir[0] + ny * ldir[1] + 0.35), 0.0, 1.0)
    halo_rgb = np.array([0.46, 0.33, 0.17], dtype=np.float32)[None, None, :] * (halo_ring[:, :, None] * 0.30)
    bg_with_halo = np.clip(bg_patch + halo_rgb, 0.0, 1.0)

    disc_aa = np.clip((1.0 - r) / 0.022, 0.0, 1.0)
    img[y0_p:y1_p, x0_p:x1_p, :] = bg_with_halo * (1.0 - disc_aa[:, :, None]) + p_comp * disc_aa[:, :, None]

    # -----------------------------------------------------------------------
    # 5 Depth Tiers of 3D-Shaded Brutalist Star Wars Hutt-Space Megastructures
    # -----------------------------------------------------------------------
    rng_city = np.random.default_rng(301306)
    win_warm = np.array([1.00, 0.84, 0.58], dtype=np.float32)   # Warm tungsten
    win_amber = np.array([0.94, 0.64, 0.26], dtype=np.float32)  # Sodium amber
    win_teal = np.array([0.52, 0.74, 0.84], dtype=np.float32)   # Muted Star Wars holo-slate

    # Restrained mid-ground facade holo-billboard palette (NO blinding neon magenta/cyan!)
    holo_pal = [
        np.array([0.88, 0.62, 0.20], dtype=np.float32),  # Hutt Gold
        np.array([0.78, 0.34, 0.16], dtype=np.float32),  # Burnt Crimson-Amber
        np.array([0.26, 0.68, 0.72], dtype=np.float32),  # Muted Holographic Teal
        np.array([0.84, 0.50, 0.18], dtype=np.float32),  # Warm Sodium-Orange
    ]

    # (n_towers, min_top_vup, max_top_vup, width_px_range, base_col, haze_strength, win_cell_px, allow_holo)
    tiers = [
        (110, 0.56, 0.79, (26, 62),  np.array([0.165, 0.125, 0.105], dtype=np.float32), 0.76, (3, 4), False),
        (86,  0.53, 0.76, (34, 82),  np.array([0.122, 0.096, 0.088], dtype=np.float32), 0.58, (3, 4), False),
        (68,  0.50, 0.73, (44, 108), np.array([0.088, 0.074, 0.074], dtype=np.float32), 0.40, (4, 5), True),
        (48,  0.46, 0.69, (58, 138), np.array([0.058, 0.052, 0.056], dtype=np.float32), 0.24, (5, 6), True),
        (32,  0.40, 0.64, (78, 178), np.array([0.036, 0.034, 0.040], dtype=np.float32), 0.12, (6, 7), True),
    ]

    smog_tint = np.array([0.44, 0.28, 0.16], dtype=np.float32)

    for tier_idx, (n_towers, min_h, max_h, w_rng, base_col, haze_base, (wcx, wcy), allow_holo) in enumerate(tiers):
        # Collect beacons & soft glows to blend cleanly over tier
        beacons: list[tuple[int, int, float]] = []

        for t in range(n_towers):
            cx_f = ((t + rng_city.uniform(0.12, 0.88)) / float(n_towers)) * W
            u_t = cx_f / float(W)
            # Dramatic urban skyline silhouette modulation: sweeping megastructure districts
            # separated by deep hazy air-traffic canyons + clear vista corridor beneath Nal Hutta!
            district_wave = 0.085 * math.sin(u_t * math.tau * 3.0 + 0.7) + 0.045 * math.cos(u_t * math.tau * 5.0 - 1.1)
            dist_planet_u = abs(((u_t - 0.455 + 0.5) % 1.0) - 0.5)
            planet_dip = 0.14 * math.exp(-((dist_planet_u / 0.075) ** 2))

            # Every ~14th tower on mid/fg tiers becomes a monumental SWTOR Hutt Citadel / Exchange Mega-Ziggurat!
            is_hero_citadel = (tier_idx >= 2) and ((t % 12) == 4) and (dist_planet_u > 0.08)
            bw = float(rng_city.uniform(w_rng[0], w_rng[1])) * (2.05 if is_hero_citadel else 1.0)
            top_v = float(rng_city.uniform(min_h, max_h)) + district_wave - planet_dip + (0.09 if is_hero_citadel else 0.0)
            top_v = max(0.32, min(0.84, top_v))
            arch = 0 if is_hero_citadel else int(rng_city.integers(0, 5))

            # Horizontal slice bounds (wrapping cleanly across 0/W seam!)
            pad_x = int(bw * 1.45) + 12
            x_center = int(round(cx_f))
            x_indices = (np.arange(x_center - pad_x, x_center + pad_x) % W)
            lx = np.arange(-pad_x, pad_x, dtype=np.float32) / max(bw * 0.5, 1.0)  # [-~2.9 .. +~2.9], body in [-1, 1]
            alx = np.abs(lx)[None, :]  # (1, sw)

            # Vertical range from slightly above spire tip down to chasm bottom
            y_top_px = max(0, int((1.0 - min(top_v + 0.14, 0.96)) * H))
            y_bot_px = H
            vy = v_up[y_top_px:y_bot_px, None]  # (sh, 1)
            sh = y_bot_px - y_top_px
            sw = len(x_indices)
            if sh <= 4 or sw <= 4:
                continue

            # Height fraction relative to tower top (`0` at chasm bottom, `1` at main roof)
            hf = np.clip((vy - 0.08) / max(top_v - 0.08, 0.12), 0.0, 2.0)

            # Build Star Wars architectural silhouette per archetype
            if arch == 0:
                # Terraced Hutt Palace / Brutalist Ziggurat + Domed Cupola
                step_w = np.where(hf < 0.55, 1.12 - 0.18 * hf, np.where(hf < 0.80, 0.82, 0.56))
                body = (alx <= step_w) & (vy <= top_v)
                # Domed cupola on crown
                dome_r = (alx / 0.42) ** 2 + ((vy - top_v) / 0.042) ** 2
                crown = (dome_r <= 1.0) & (vy >= top_v - 0.005)
                # Cantilevered promenade ring at 76% height
                ring_v = top_v * 0.78
                ledge = (alx <= 1.24) & (np.abs(vy - ring_v) < 0.0085)
                spire = (alx <= 0.045) & (vy <= top_v + 0.075) & (vy >= top_v)
            elif arch == 1:
                # Exchange Corporate Arcology: Twin-flanked monolith with central vertical slot
                taper = 1.02 - 0.16 * np.clip(hf, 0.0, 1.0)
                body = (alx <= taper) & (vy <= top_v)
                # Recessed twin crown fins
                crown = (alx <= 0.68) & (alx >= 0.24) & (vy <= top_v + 0.036) & (vy >= top_v - 0.01)
                ledge = (alx <= 1.12) & (np.abs(vy - top_v * 0.86) < 0.006)
                spire = (alx <= 0.035) & (vy <= top_v + 0.095) & (vy >= top_v)
            elif arch == 2:
                # Industrial Refinery / Vogga Fuel Silo & Smokestacks
                body = (alx <= 1.05) & (vy <= top_v * 0.90)
                crown = ((np.abs(alx - 0.46) <= 0.15) & (vy <= top_v + 0.050) & (vy >= top_v * 0.72))
                ledge = (alx <= 1.32) & (np.abs(vy - top_v * 0.66) < 0.009)
                spire = ((np.abs(alx - 0.46) <= 0.05) & (vy <= top_v + 0.082) & (vy >= top_v))
            elif arch == 3:
                # Cantilevered Landing-Pad Arcology
                taper = 1.08 - 0.22 * np.clip(hf, 0.0, 1.0)
                body = (alx <= taper) & (vy <= top_v)
                crown = (alx <= 0.48) & (vy <= top_v + 0.028)
                # Protruding landing deck cantilever to one side
                pad_side = 1.0 if (t % 2 == 0) else -1.0
                pad_v = top_v * rng_city.uniform(0.68, 0.86)
                ledge = ((lx[None, :] * pad_side >= 0.4) & (lx[None, :] * pad_side <= 1.72) & (np.abs(vy - pad_v) < 0.0075))
                spire = (alx <= 0.04) & (vy <= top_v + 0.068) & (vy >= top_v)
            else:
                # Dense Undercity Hab-Block with Sky-Bridge
                body = (alx <= 1.0) & (vy <= top_v)
                crown = (alx <= 0.72) & (vy <= top_v + 0.020)
                br_v = top_v * rng_city.uniform(0.55, 0.80)
                ledge = (alx <= 2.25) & (np.abs(vy - br_v) < 0.007)
                spire = (alx <= 0.03) & (vy <= top_v + 0.055) & (vy >= top_v)

            mask = body | crown | ledge | spire
            if not np.any(mask):
                continue

            # 3D Directional Architectural Shading across width lx:
            #   Left bevel catches warm dusk key rim light; right face falls into cool slate shadow;
            #   Vertical pilaster ribs & horizontal mechanical setback cornices break up flat slabs!
            key_side = np.clip(0.5 - lx[None, :] * 0.55, 0.0, 1.0)
            ribs = 0.88 + 0.12 * np.cos(lx[None, :] * math.pi * (4.0 + (t % 4) * 2.0))
            mech_band = (((vy * 140.0 + t * 0.37) % 1.0) < 0.14).astype(np.float32)
            shade_var = rng_city.uniform(0.86, 1.15)
            facade = base_col[None, None, :] * shade_var * ribs[:, :, None]
            # Warm golden-ochre key bevel on left edge + subtle warm uplight from chasm below
            uplight = np.clip((0.55 - vy) / 0.42, 0.0, 1.0) ** 1.35
            facade = facade * (0.78 + 0.36 * key_side[:, :, None]) * (1.0 - 0.18 * mech_band[:, :, None])
            facade += np.array([0.085, 0.052, 0.025], dtype=np.float32)[None, None, :] * (key_side[:, :, None] * 0.55 + uplight[:, :, None] * 0.75)
            # Highlight top cornice & landing pad deck rim slightly
            rim_edge = ledge.astype(np.float32)
            facade += np.array([0.07, 0.05, 0.03], dtype=np.float32)[None, None, :] * rim_edge[:, :, None]

            # Realistic Architectural Window Illumination (organized in floor bands & bay columns,
            # dark mechanical floors, clustered occupancy — NOT uniform dot matrices!)
            px_abs = x_indices[None, :]
            py_abs = np.arange(y_top_px, y_bot_px)[:, None]
            wx_in = (px_abs % wcx) < max(1, wcx - 2)
            wy_in = (py_abs % wcy) < max(1, wcy - 2)
            # Floor band grouping: dark mechanical band every 7-11 floors
            floor_id = py_abs // wcy
            col_id = (px_abs + t * 13) // wcx
            not_mech_floor = ((floor_id + t) % (7 + (t % 5))) != 0
            # Deterministic office-cluster occupancy hash
            cluster_h = ((floor_id * 73856093) ^ ((col_id // 3) * 19349663) ^ (t * 83492791)) & 31
            cell_h = ((floor_id * 2654435761) ^ (col_id * 2246822519) ^ (t * 911382323)) & 31
            occ_thresh = 16 if tier_idx < 2 else (14 if tier_idx < 4 else 12)
            in_win_zone = body & (alx < 0.84) & (vy < top_v - 0.015) & (vy > 0.09) & (~spire) & (~ledge)
            lit_win = in_win_zone & wx_in & wy_in & not_mech_floor & (cluster_h >= 10) & (cell_h >= occ_thresh)

            # Warm tungsten (62%), sodium amber (28%), cool office teal (10%)
            hue_sel = ((floor_id * 37 + col_id * 17 + t) & 15)
            w_col = np.where(
                (hue_sel < 10)[:, :, None],
                win_warm[None, None, :],
                np.where((hue_sel < 14)[:, :, None], win_amber[None, None, :], win_teal[None, None, :]),
            )
            # Smoothly feather windows out into the lower chasm smog (zero flat cutoff line!)
            chasm_win_fade = np.clip((vy - 0.09) / 0.20, 0.0, 1.0)[:, :, None]
            w_bright = ((0.35 + 0.65 * ((cell_h & 7) / 7.0))[:, :, None]) * chasm_win_fade
            w_tier_str = [0.22, 0.36, 0.54, 0.72, 0.88][tier_idx]
            facade = np.where(lit_win[:, :, None], facade * (1.0 - w_tier_str * 0.75 * chasm_win_fade) + w_col * (w_tier_str * w_bright), facade)

            # Restrained embedded mid/foreground facade holo-signs (SWTOR Hutt gold/amber/teal, smog-veiled)
            if allow_holo and (t % 3 == 0) and bw >= 54:
                h_col = holo_pal[(t + tier_idx) % len(holo_pal)]
                h_v = top_v * rng_city.uniform(0.62, 0.84)
                h_x = rng_city.uniform(-0.42, 0.42)
                if t % 6 == 0:
                    # Horizontal embedded marquee strip
                    hw_s, hh_s = 0.44, 0.014
                else:
                    # Vertical architectural holo-banner
                    hw_s, hh_s = 0.14, 0.048
                in_holo = body & (np.abs(lx[None, :] - h_x) < hw_s) & (np.abs(vy - h_v) < hh_s)
                if np.any(in_holo):
                    # Scanline + inner frame texture on distant holo-ad
                    holo_scan = 0.72 + 0.28 * np.sin(py_abs * 1.6)
                    holo_str = 0.42 if tier_idx == 2 else (0.56 if tier_idx == 3 else 0.68)
                    facade = np.where(in_holo[:, :, None], facade * 0.35 + h_col[None, None, :] * (holo_str * holo_scan[:, :, None]), facade)

            # Atmospheric perspective haze into polluted amber-ochre smog (stronger lower down in chasm)
            local_smog = cloud_lg[y_top_px:y_bot_px, x_indices]
            haze_v = np.clip(haze_base * (0.48 + 0.62 * np.clip((0.68 - vy) / 0.55, 0.0, 1.0)) + 0.08 * (local_smog - 0.5), 0.04, 0.90)
            col_hazed = facade * (1.0 - haze_v[:, :, None]) + smog_tint[None, None, :] * haze_v[:, :, None]

            # Composite tower into panorama
            dst = img[y_top_px:y_bot_px, x_indices, :]
            img[y_top_px:y_bot_px, x_indices, :] = np.where(mask[:, :, None], col_hazed, dst)

            # Record crisp tiny aviation beacon on select tall spires
            if (t % 3 == 0) and tier_idx >= 1:
                by_px = int((1.0 - min(top_v + (0.075 if arch == 0 else (0.095 if arch == 1 else 0.068)), 0.95)) * H)
                if 4 <= by_px < H - 4:
                    beacons.append((x_center % W, by_px, 0.45 + 0.14 * tier_idx))

        # Paint soft radial-haloed aviation warning beacons (NOT blocky orange squares!)
        for bx, by, bstr in beacons:
            rad = 6
            for dy in range(-rad, rad + 1):
                yy_b = by + dy
                if yy_b < 0 or yy_b >= H:
                    continue
                for dx in range(-rad, rad + 1):
                    d2 = dx * dx + dy * dy
                    if d2 > rad * rad:
                        continue
                    xx_b = (bx + dx) % W
                    core = math.exp(-d2 / 1.4)
                    halo = math.exp(-d2 / 9.5) * 0.35
                    w_b = (core + halo) * bstr
                    img[yy_b, xx_b] = np.minimum(1.0, img[yy_b, xx_b] + np.array([0.98, 0.38, 0.14], dtype=np.float32) * w_b)

        # Interleaved volumetric chasm smog veil between city tiers (deepens parallax!)
        if tier_idx < len(tiers) - 1:
            veil_band = np.clip((0.52 - v_up[:, None]) / 0.42, 0.0, 1.0) ** 1.35
            veil_a = veil_band * (0.14 + 0.10 * cloud_md) * (0.95 - 0.15 * tier_idx)
            veil_col = np.array([0.38, 0.24, 0.14], dtype=np.float32)[None, None, :]
            img = img * (1.0 - veil_a[:, :, None]) + veil_col * veil_a[:, :, None]

    # Smooth lower chasm fog fade at bottom 18% -> exact match to [0.18, 0.14, 0.11] fog_colour
    chasm_fade = np.clip((0.18 - v_up[:, None]) / 0.18, 0.0, 1.0) ** 1.25
    chasm_noise = 0.85 + 0.15 * cloud_lg
    img = img * (1.0 - chasm_fade[:, :, None] * 0.92) + (chasm_c[None, None, :] * chasm_noise[:, :, None]) * (chasm_fade[:, :, None] * 0.92)

    # Gentle filmic highlight compression so skybox NEVER clips or blows out bloom
    img = np.clip(img / (1.0 + 0.12 * np.max(img, axis=-1, keepdims=True)), 0.0, 0.95)
    save_png(tex_dir / "pr_nar_skyline.png", img)


# ---------------------------------------------------------------------------
# 2. High-Craft 16-Sign Canon Aurebesh Atlas (4x4 = 2048x2048) & 8 Vertical Banners (2048x1024)
#    Every tile has its OWN silhouette (octagonal, circular medallion, heraldic shield, slanted
#    racing wing, notched industrial plate, sleek ticker strip), iconic Star Wars vector emblem,
#    and lore-accurate Hutt Space palette!
# ---------------------------------------------------------------------------

def _draw_icon(kind: str, h: int, w: int, cx: float, cy: float, r: float, aspect_x: float = 1.0) -> tuple[np.ndarray, np.ndarray]:
    """
    Renders crisp anti-aliased Star Wars graphic icons in isotropic pixel space.
    Set `aspect_x > 1.0` to pre-compress horizontally when the square tile will be displayed on a
    wide rectangular marquee (e.g. `aspect_x = 2.0` for a 2:1 marquee -> 100% circular icons in 3D!).
    Returns `(primary_mask, accent_mask)` both float32 [0..1] of shape `(h, w)`.
    """
    yy, xx = np.mgrid[0:h, 0:w].astype(np.float32)
    px = (xx + 0.5) - cx * float(w)
    py = (float(h) - 0.5 - yy) - cy * float(h)
    rad_px = r * float(min(w, h))
    nx = (px * aspect_x) / max(rad_px, 1.0)
    ny = py / max(rad_px, 1.0)
    rr = np.sqrt(nx * nx + ny * ny)
    ang = np.arctan2(ny, nx)
    aa = (2.0 * max(1.0, aspect_x * 0.75)) / max(rad_px, 1.0)

    def soft_in(sdf: np.ndarray) -> np.ndarray:
        return np.clip((aa - sdf) / (2.0 * aa), 0.0, 1.0)

    def ring(r0: float, thick: float) -> np.ndarray:
        return soft_in(np.abs(rr - r0) - thick)

    def box(x0: float, x1: float, y0: float, y1: float) -> np.ndarray:
        dx = np.maximum(x0 - nx, nx - x1)
        dy = np.maximum(y0 - ny, ny - y1)
        return soft_in(np.maximum(dx, dy))

    def seg(p0: tuple[float, float], p1: tuple[float, float], half_w: float) -> np.ndarray:
        vx, vy = p1[0] - p0[0], p1[1] - p0[1]
        l2 = vx * vx + vy * vy + 1e-8
        t = np.clip(((nx - p0[0]) * vx + (ny - p0[1]) * vy) / l2, 0.0, 1.0)
        d = np.sqrt((nx - (p0[0] + t * vx)) ** 2 + (ny - (p0[1] + t * vy)) ** 2)
        return soft_in(d - half_w)

    pri = np.zeros((h, w), dtype=np.float32)
    acc = np.zeros((h, w), dtype=np.float32)

    if kind == "chalice":
        # Star Wars Cantina / Juma Juice flared goblet + effervescent bubbles + orbital arc
        cup = (ny > 0.02) & (ny < 0.72) & (np.abs(nx) < (0.14 + 0.62 * np.clip((ny - 0.02) / 0.70, 0.0, 1.0)))
        cup_hollow = (ny > 0.16) & (ny < 0.64) & (np.abs(nx) < (0.08 + 0.44 * np.clip((ny - 0.16) / 0.56, 0.0, 1.0)))
        cup_m = cup.astype(np.float32) * (1.0 - 0.65 * cup_hollow.astype(np.float32))
        stem = box(-0.08, 0.08, -0.68, 0.05)
        foot = box(-0.44, 0.44, -0.78, -0.62)
        pri = np.maximum(np.maximum(cup_m, stem), foot)
        # Floating drink bubbles & crescent rim garnish
        for bx, by, br in [(-0.14, 0.42, 0.10), (0.18, 0.54, 0.08), (0.02, 0.78, 0.07), (0.28, 0.78, 0.09)]:
            acc = np.maximum(acc, soft_in(np.sqrt((nx - bx) ** 2 + (ny - by) ** 2) - br))
        acc = np.maximum(acc, ring(0.92, 0.045) * (ny < 0.35).astype(np.float32))
    elif kind == "pazaak":
        # Twin fanned Pazaak / Sabacc casino cards with +/- pip motifs
        for sgn, ox, oy, ang_r in [(-1.0, -0.22, -0.04, 0.22), (1.0, 0.22, 0.06, -0.20)]:
            ca, sa = math.cos(ang_r), math.sin(ang_r)
            rx = (nx - ox) * ca - (ny - oy) * sa
            ry = (nx - ox) * sa + (ny - oy) * ca
            card_o = soft_in(np.maximum(np.abs(rx) - 0.42, np.abs(ry) - 0.62))
            card_i = soft_in(np.maximum(np.abs(rx) - 0.33, np.abs(ry) - 0.53))
            border = np.clip(card_o - card_i * 0.88, 0.0, 1.0)
            if sgn < 0:
                acc = np.maximum(acc, border)
                # Minus pip on left card
                acc = np.maximum(acc, soft_in(np.maximum(np.abs(rx) - 0.18, np.abs(ry) - 0.055)))
            else:
                pri = np.maximum(pri, border)
                # Plus pip on right card
                plus_h = soft_in(np.maximum(np.abs(rx) - 0.18, np.abs(ry) - 0.055))
                plus_v = soft_in(np.maximum(np.abs(rx) - 0.055, np.abs(ry) - 0.18))
                pri = np.maximum(pri, np.maximum(plus_h, plus_v))
    elif kind == "hutt_crest":
        # Heraldic Hutt Cartel twin-crescent & diamond-crown sigil
        pri = np.maximum(pri, ring(0.76, 0.065) * (ny > -0.35).astype(np.float32))
        pri = np.maximum(pri, ring(0.46, 0.055))
        # Central 4-point starburst diamond
        d_star = np.abs(nx) * 1.15 + np.abs(ny) * 0.85
        pri = np.maximum(pri, soft_in(d_star - 0.36))
        for sy in (-0.52, -0.72):
            acc = np.maximum(acc, seg((-0.65, sy), (0.0, sy - 0.16), 0.055))
            acc = np.maximum(acc, seg((0.65, sy), (0.0, sy - 0.16), 0.055))
        acc = np.maximum(acc, seg((-0.88, 0.15), (-0.52, 0.72), 0.055))
        acc = np.maximum(acc, seg((0.88, 0.15), (0.52, 0.72), 0.055))
    elif kind == "reticle":
        # Exchange Bounty Hunter sniper targeting crosshair reticle
        pri = np.maximum(pri, ring(0.84, 0.055) * (np.abs(np.sin(ang * 2.0)) > 0.30).astype(np.float32))
        acc = np.maximum(acc, ring(0.52, 0.040))
        for p0, p1 in [((-0.98, 0.0), (-0.36, 0.0)), ((0.36, 0.0), (0.98, 0.0)), ((0.0, -0.98), (0.0, -0.36)), ((0.0, 0.36), (0.0, 0.98))]:
            pri = np.maximum(pri, seg(p0, p1, 0.045))
        acc = np.maximum(acc, soft_in(rr - 0.16))
    elif kind == "starship":
        # Top-down Corellian freighter / Starport shuttle inside landing ring
        acc = np.maximum(acc, ring(0.88, 0.050))
        # Circular saucer hull + forward twin mandibles + rear thruster bar
        hull = soft_in(np.sqrt(nx * nx + (ny + 0.06) ** 2) - 0.44)
        mand_l = box(-0.28, -0.07, 0.10, 0.68)
        mand_r = box(0.07, 0.28, 0.10, 0.68)
        wing_c = box(0.32, 0.62, -0.10, 0.18)
        pri = np.maximum(np.maximum(hull, np.maximum(mand_l, mand_r)), wing_c)
        acc = np.maximum(acc, box(-0.34, 0.34, -0.60, -0.48))
    elif kind == "swoop":
        # Stylized forward swoop racer with twin swept outrigger vanes & speed lines
        body = soft_in(np.abs(nx) * 2.6 + np.abs(ny) * 0.85 - 0.62)
        vane_l = seg((-0.18, 0.10), (-0.86, 0.64), 0.075)
        vane_r = seg((0.18, 0.10), (0.86, 0.64), 0.075)
        fin_l = seg((-0.24, -0.36), (-0.78, -0.64), 0.065)
        fin_r = seg((0.24, -0.36), (0.78, -0.64), 0.065)
        pri = np.maximum(np.maximum(body, np.maximum(vane_l, vane_r)), np.maximum(fin_l, fin_r))
        acc = np.maximum(acc, seg((-0.92, -0.05), (-0.42, -0.05), 0.04))
        acc = np.maximum(acc, seg((0.42, -0.05), (0.92, -0.05), 0.04))
        acc = np.maximum(acc, soft_in(np.sqrt(nx * nx + (ny - 0.22) ** 2) - 0.16))
    elif kind == "droid_cog":
        # Czerka / Ship Parts hexagonal gear-cog with astromech dome silhouette
        teeth = 0.78 + 0.12 * (np.cos(ang * 8.0) > 0.1).astype(np.float32)
        cog = soft_in(rr - teeth) * (1.0 - soft_in(rr - 0.56))
        acc = np.maximum(acc, cog)
        dome = soft_in(rr - 0.38) * (ny > -0.08).astype(np.float32)
        chassis = box(-0.32, 0.32, -0.44, -0.04)
        eye = soft_in(np.sqrt(nx * nx + (ny - 0.18) ** 2) - 0.10)
        pri = np.clip(np.maximum(dome, chassis) - eye * 0.85, 0.0, 1.0)
    elif kind == "fuel_drums":
        # Vogga Fuel Docks twin pressurized canisters + warning bands
        for ox in (-0.36, 0.36):
            drum = box(ox - 0.24, ox + 0.24, -0.64, 0.54)
            cap = soft_in(np.sqrt((nx - ox) ** 2 + (ny - 0.54) ** 2) - 0.24)
            pri = np.maximum(pri, np.maximum(drum, cap))
            for by in (-0.28, 0.18):
                acc = np.maximum(acc, box(ox - 0.27, ox + 0.27, by - 0.06, by + 0.06))
        acc = np.maximum(acc, seg((-0.36, 0.78), (0.36, 0.78), 0.055))
    elif kind == "scales":
        # Refugee Bazaar / Black Market trade scales & credit diamond
        pri = np.maximum(pri, seg((0.0, -0.72), (0.0, 0.68), 0.06))
        pri = np.maximum(pri, seg((-0.78, 0.44), (0.78, 0.44), 0.055))
        pri = np.maximum(pri, box(-0.42, 0.42, -0.78, -0.64))
        for ox in (-0.64, 0.64):
            acc = np.maximum(acc, seg((ox, 0.44), (ox - 0.20, -0.06), 0.035))
            acc = np.maximum(acc, seg((ox, 0.44), (ox + 0.20, -0.06), 0.035))
            acc = np.maximum(acc, soft_in(np.sqrt((nx - ox) ** 2 + (ny + 0.06) ** 2) - 0.24) * (ny < -0.04).astype(np.float32))
    elif kind == "medical":
        # Clinical Kolto / Med-Stims hexagonal frame + crisp medical cross
        hex_d = np.maximum(np.abs(nx) * 0.866 + np.abs(ny) * 0.5, np.abs(ny))
        acc = np.maximum(acc, soft_in(np.abs(hex_d - 0.82) - 0.06))
        pri = np.maximum(box(-0.18, 0.18, -0.54, 0.54), box(-0.54, 0.54, -0.18, 0.18))
    elif kind == "wrench":
        # Salvage & Repairs crossed hydrospanner wrench + rivet ring
        acc = np.maximum(acc, ring(0.86, 0.05))
        shaft = seg((-0.56, -0.56), (0.50, 0.50), 0.10)
        head1 = soft_in(np.sqrt((nx - 0.52) ** 2 + (ny - 0.52) ** 2) - 0.28)
        notch1 = soft_in(np.sqrt((nx - 0.68) ** 2 + (ny - 0.68) ** 2) - 0.18)
        head2 = soft_in(np.sqrt((nx + 0.54) ** 2 + (ny + 0.54) ** 2) - 0.24)
        pri = np.clip(np.maximum(shaft, np.maximum(head1 - notch1, head2)), 0.0, 1.0)
        acc = np.maximum(acc, seg((-0.52, 0.52), (0.52, -0.52), 0.065))
    elif kind == "biohazard":
        # Jekk'Jekk Tarr 3-lobe cyanogen chemical hazard trefoil
        for k in range(3):
            a = k * (math.tau / 3.0) + math.pi * 0.5
            lx, ly = math.cos(a) * 0.38, math.sin(a) * 0.38
            lobe = soft_in(np.sqrt((nx - lx) ** 2 + (ny - ly) ** 2) - 0.38)
            cut = soft_in(np.sqrt((nx - lx * 1.38) ** 2 + (ny - ly * 1.38) ** 2) - 0.24)
            pri = np.maximum(pri, np.clip(lobe - cut, 0.0, 1.0))
        pri = np.clip(pri - soft_in(rr - 0.20), 0.0, 1.0)
        acc = np.maximum(acc, ring(0.28, 0.045))
        acc = np.maximum(acc, ring(0.90, 0.05))
    elif kind == "breather":
        # Alien Lounge / Gas-Mask breather diamond emblem
        dm = np.abs(nx) + np.abs(ny)
        acc = np.maximum(acc, soft_in(np.abs(dm - 0.92) - 0.065))
        # Twin respirator filter pods + visor band
        pri = np.maximum(pri, box(-0.42, 0.42, 0.06, 0.34))
        for ox in (-0.30, 0.30):
            pri = np.maximum(pri, soft_in(np.sqrt((nx - ox) ** 2 + (ny + 0.26) ** 2) - 0.22))
        pri = np.maximum(pri, soft_in(np.sqrt(nx * nx + (ny + 0.06) ** 2) - 0.26))
    elif kind == "starburst":
        # VIP Lounge / Sector Medallion radiant sunburst & crescent
        rays = (np.abs(np.sin(ang * 6.0)) > 0.72).astype(np.float32) * soft_in(rr - 0.88) * (1.0 - soft_in(rr - 0.38))
        pri = np.maximum(pri, rays)
        acc = np.maximum(acc, ring(0.36, 0.055))
        pri = np.maximum(pri, soft_in(rr - 0.22))

    return np.clip(pri, 0.0, 1.0), np.clip(acc, 0.0, 1.0)


def _compose_varied_sign_tile(
    S: int,
    shape: str,
    icon: str,
    headline: str,
    subline: str,
    c_primary: tuple[float, float, float],
    c_accent: tuple[float, float, float],
    c_bg: tuple[float, float, float],
    c_tri: tuple[float, float, float] | None = None,
    worn: bool = False,
    arrows: bool = False,
    hazard_bars: bool = False,
    seed: int = 101,
    aspect_x: float = 1.0,
) -> np.ndarray:
    """
    Renders one genuinely distinct Star Wars holographic sign tile (`S x S x 4` RGBA)
    with custom alpha cutout silhouette (`octagon`, `circle`, `shield`, `slanted`, `notched`,
    `ticker`, `panel`, `riveted`) and vector iconography — NEVER samey cloned boxes!
    """
    yy, xx = np.mgrid[0:S, 0:S].astype(np.float32)
    u = (xx + 0.5) / float(S)
    v = 1.0 - (yy + 0.5) / float(S)  # 0=bottom, 1=top
    cu, cv = u - 0.5, v - 0.5
    c3 = c_tri if c_tri is not None else c_accent

    # 1. Silhouette signed distance (`<= 0` inside sign)
    if shape == "circle":
        sdf = np.sqrt(cu * cu + cv * cv) - 0.465
    elif shape == "octagon":
        sdf = np.maximum(np.maximum(np.abs(cu), np.abs(cv)) - 0.455, (np.abs(cu) + np.abs(cv)) - 0.72)
    elif shape == "shield":
        # Heraldic Hutt tapered hexagonal shield
        taper = 0.45 - 0.16 * np.clip(-cv * 2.0, 0.0, 1.0)
        sdf = np.maximum(np.maximum(np.abs(cu) - taper, np.abs(cv) - 0.45), (np.abs(cu) * 0.75 - cv) - 0.54)
    elif shape == "slanted":
        # Dynamic swoop-racing parallelogram speed plaque
        su = cu - cv * 0.16
        sdf = np.maximum(np.abs(su) - 0.405, np.abs(cv) - 0.42)
    elif shape == "ticker":
        # Borderless sleek horizontal scrolling strip (transparent top/bottom margins!)
        sdf = np.abs(cv) - 0.36
    elif shape == "notched":
        # Cutaway Star Wars tactical holo-tablet (chamfered top-left & bottom-right corners)
        base_b = np.maximum(np.abs(cu) - 0.465, np.abs(cv) - 0.44)
        c_tl = (-cu + cv) - 0.72
        c_br = (cu - cv) - 0.72
        sdf = np.maximum(base_b, np.maximum(c_tl, c_br))
    else:
        # Rounded/beveled rectangular panel or riveted industrial plate
        sdf = np.maximum(np.abs(cu) - 0.465, np.abs(cv) - 0.445)

    aa = 2.0 / float(S)
    inside = np.clip((aa - sdf) / (2.0 * aa), 0.0, 1.0)
    border_outer = np.clip((0.022 - np.abs(sdf + 0.012)) / (2.0 * aa), 0.0, 1.0) * inside
    border_inner = np.clip((0.008 - np.abs(sdf + 0.044)) / (2.0 * aa), 0.0, 1.0) * inside

    rgb = np.zeros((S, S, 3), dtype=np.float32)
    for ch in range(3):
        rgb[:, :, ch] = c_bg[ch]

    # Subtle radial holo-glow + fine coordinate grid inside silhouette
    rad_g = np.exp(-((cu / 0.44) ** 2 + (cv / 0.40) ** 2)) * 0.18
    grid = np.maximum(
        (np.abs(((v * 20.0) % 1.0) - 0.5) > 0.475).astype(np.float32),
        (np.abs(((u * 20.0) % 1.0) - 0.5) > 0.475).astype(np.float32),
    ) * 0.06
    for ch in range(3):
        rgb[:, :, ch] += rad_g * c_primary[ch] * 0.55 + grid * c_accent[ch]

    # 2. Layout-specific composition (icon + Aurebesh placement varies dramatically per shape!)
    pri_m = np.zeros((S, S), dtype=np.float32)
    acc_m = np.zeros((S, S), dtype=np.float32)
    tri_m = np.zeros((S, S), dtype=np.float32)

    if shape == "circle":
        # Concentric circular medallion: outer segmented radar ring, icon upper center, Aurebesh ribbon!
        rr_c = np.sqrt(cu * cu + cv * cv)
        ang_c = np.arctan2(cv, cu)
        seg_ring = ((np.abs(rr_c - 0.415) < 0.012) & (np.abs(np.sin(ang_c * 4.0)) > 0.28)).astype(np.float32)
        acc_m = np.maximum(acc_m, seg_ring)
        ip, ia = _draw_icon(icon, S, S, 0.50, 0.735, 0.135, aspect_x=aspect_x)
        pri_m = np.maximum(pri_m, ip)
        tri_m = np.maximum(tri_m, ia)
        # Frosted dark horizontal ribbon band across equator (clean gap below top icon!)
        band = (np.abs(v - 0.455) < 0.115) & (np.abs(cu) < 0.40)
        band_rule = ((np.abs(v - 0.570) < 0.009) | (np.abs(v - 0.340) < 0.009)) & (np.abs(cu) < 0.385)
        for ch in range(3):
            rgb[:, :, ch] = np.where(band, c_bg[ch] * 0.55, rgb[:, :, ch])
        acc_m = np.maximum(acc_m, band_rule.astype(np.float32))
        head = render_aurebesh_text(S, S, headline, 0.14, 0.86, 0.37, 0.54, stroke_frac=0.082)
        sub = render_aurebesh_text(S, S, subline, 0.22, 0.78, 0.19, 0.30, stroke_frac=0.075)
        pri_m = np.maximum(pri_m, head)
        tri_m = np.maximum(tri_m, sub)
    elif shape == "shield":
        # Heraldic crest top, bold stacked 2-line Aurebesh below
        ip, ia = _draw_icon(icon, S, S, 0.50, 0.73, 0.155, aspect_x=aspect_x)
        pri_m = np.maximum(pri_m, ip)
        tri_m = np.maximum(tri_m, ia)
        head = render_aurebesh_text(S, S, headline, 0.14, 0.86, 0.36, 0.54, stroke_frac=0.082)
        sub = render_aurebesh_text(S, S, subline, 0.22, 0.78, 0.19, 0.31, stroke_frac=0.076)
        pri_m = np.maximum(pri_m, head)
        acc_m = np.maximum(acc_m, sub)
        acc_m = np.maximum(acc_m, ((np.abs(v - 0.34) < 0.008) & (np.abs(cu) < 0.28)).astype(np.float32))
    elif shape == "octagon" and icon == "biohazard":
        # Bold stop-sign toxic octagon: huge trefoil top-center + warning text below
        ip, ia = _draw_icon(icon, S, S, 0.50, 0.70, 0.17, aspect_x=aspect_x)
        pri_m = np.maximum(pri_m, ip)
        acc_m = np.maximum(acc_m, ia)
        head = render_aurebesh_text(S, S, headline, 0.14, 0.86, 0.33, 0.50, stroke_frac=0.085)
        sub = render_aurebesh_text(S, S, subline, 0.19, 0.81, 0.17, 0.28, stroke_frac=0.076)
        pri_m = np.maximum(pri_m, head)
        acc_m = np.maximum(acc_m, sub)
    elif shape == "ticker":
        # Seamless horizontally tiling borderless wide scrolling ticker!
        rails = ((np.abs(v - 0.84) < 0.016) | (np.abs(v - 0.16) < 0.016)).astype(np.float32)
        dashes = (((u * 12.0) % 1.0) < 0.55).astype(np.float32) * ((np.abs(v - 0.77) < 0.012) | (np.abs(v - 0.23) < 0.012)).astype(np.float32)
        acc_m = np.maximum(acc_m, rails)
        tri_m = np.maximum(tri_m, dashes)
        head = render_aurebesh_text(S, S, headline, 0.03, 0.97, 0.30, 0.70, stroke_frac=0.078)
        pri_m = np.maximum(pri_m, head)
    elif shape == "slanted":
        # Dynamic slanted racing wing: swoop emblem on left + speed lines + bold Aurebesh
        ip, ia = _draw_icon(icon, S, S, 0.26, 0.59, 0.165, aspect_x=aspect_x)
        pri_m = np.maximum(pri_m, ip)
        tri_m = np.maximum(tri_m, ia)
        head = render_aurebesh_text(S, S, headline, 0.39, 0.88, 0.46, 0.76, stroke_frac=0.084)
        sub = render_aurebesh_text(S, S, subline, 0.17, 0.82, 0.20, 0.35, stroke_frac=0.076)
        pri_m = np.maximum(pri_m, head)
        tri_m = np.maximum(tri_m, sub)
        # Diagonal speed bars across lower-right
        spd = ((np.abs(v - 0.40) < 0.012) & (u > 0.39) & (u < 0.88)).astype(np.float32)
        acc_m = np.maximum(acc_m, spd)
    else:
        # Icon-left + stacked Aurebesh-right asymmetric Star Wars commercial / industrial layout!
        icx = 0.19 if aspect_x > 1.3 else 0.22
        div_x = 0.31 if aspect_x > 1.3 else 0.39
        ip, ia = _draw_icon(icon, S, S, icx, 0.58, 0.175 if aspect_x > 1.3 else 0.155, aspect_x=aspect_x)
        pri_m = np.maximum(pri_m, ip)
        tri_m = np.maximum(tri_m, ia)
        # Vertical accent divider separating emblem bay from typography bay
        vdiv = ((np.abs(u - div_x) < 0.007) & (v > 0.32) & (v < 0.84)).astype(np.float32)
        hdiv = ((np.abs(v - 0.30) < 0.009) & (u > 0.08) & (u < 0.92)).astype(np.float32)
        acc_m = np.maximum(acc_m, np.maximum(vdiv, hdiv))
        x_head_start = div_x + 0.03
        x_head_end = 0.75 if arrows else 0.91
        head = render_aurebesh_text(S, S, headline, x_head_start, x_head_end, 0.44, 0.78, stroke_frac=0.082)
        sub = render_aurebesh_text(S, S, subline, 0.10, 0.90, 0.14, 0.26, stroke_frac=0.074)
        pri_m = np.maximum(pri_m, head)
        tri_m = np.maximum(tri_m, sub)
        if arrows:
            # Triple directional Starport / Fuel Docks chevrons (`>>>`) cleanly right of title!
            for ax in (0.81, 0.855, 0.90):
                d_ch = np.abs((u - ax) + np.abs(v - 0.60) * 0.30)
                ch_m = ((d_ch < 0.012) & (np.abs(v - 0.60) < 0.12)).astype(np.float32)
                acc_m = np.maximum(acc_m, ch_m)

    if hazard_bars:
        chev = ((((u * 12.0 + v * 4.0) % 1.0) < 0.48) & (((v > 0.85) & (v < 0.93)) | ((v > 0.07) & (v < 0.15))) & (u > 0.06) & (u < 0.94))
        acc_m = np.maximum(acc_m, chev.astype(np.float32) * 0.92)
    if shape == "riveted":
        # Industrial bolted rivets around corners
        for rx in (0.09, 0.91):
            for ry in (0.11, 0.89):
                acc_m = np.maximum(acc_m, (np.sqrt((u - rx) ** 2 + (v - ry) ** 2) < 0.018).astype(np.float32))

    # Soft holographic glow halos
    pri_halo = _separable_blur(pri_m, radius=max(3, S // 110), wrap_x=(shape == "ticker"))
    acc_halo = _separable_blur(np.maximum(acc_m, border_outer), radius=max(2, S // 160), wrap_x=(shape == "ticker"))

    for ch in range(3):
        rgb[:, :, ch] += border_outer * c_accent[ch] * 0.94 + border_inner * c3[ch] * 0.55
        rgb[:, :, ch] += acc_halo * c_accent[ch] * 0.28 + acc_m * c_accent[ch] * 0.90
        rgb[:, :, ch] += tri_m * c3[ch] * 0.90
        rgb[:, :, ch] += pri_halo * c_primary[ch] * 0.42 + pri_m * (c_primary[ch] * 0.94 + 0.12)

    # Holographic scanlines
    scan = 0.85 + 0.15 * np.sin(v * math.tau * (S * 0.15))
    rgb *= scan[:, :, None]

    if worn:
        grime = _fbm(S, S, seed, octaves=4, base_div=24, tile_x=False)
        dead = 1.0 - 0.36 * np.exp(-(((u - 0.66) / 0.05) ** 2)) * np.clip((grime - 0.36) * 2.4, 0.0, 1.0)
        rgb *= dead[:, :, None] * (0.78 + 0.26 * grime[:, :, None])

    # Bloom-safe compression + true silhouette alpha cutout (transparent outside custom shapes!)
    rgb = np.clip(rgb, 0.0, 0.94)
    base_alpha = 0.88 if shape in ("circle", "shield", "ticker") else 0.95
    alpha = inside * np.clip(base_alpha + 0.12 * np.maximum(pri_m, border_outer), 0.0, 1.0)
    return np.concatenate([rgb * inside[:, :, None], alpha[:, :, None]], axis=-1)


def generate_nar_signs_atlas(tex_dir: Path) -> None:
    """
    2048x2048 4x4 grid of 16 genuinely distinct SWTOR/KOTOR II canon Aurebesh holographic signs
    (512x512 RGBA per tile, varied silhouettes, vector iconography, and lore palettes).
    """
    T = 512
    atlas = np.zeros((T * 4, T * 4, 4), dtype=np.float32)

    # 16 distinct tiles (row-major 0..15):
    tiles = [
        # Row 0: Affluent Entertainment & Hutt Promenade
        ("octagon",  "chalice",    "CANTINA",    "JUMA JUICE • LOUNGE",       (0.98, 0.74, 0.24), (0.88, 0.30, 0.15), (0.068, 0.036, 0.024), (0.96, 0.56, 0.22), False, False, False, 101),
        ("notched",  "pazaak",     "PAZAAK",     "SABACC • HIGH STAKES",      (1.00, 0.80, 0.26), (0.90, 0.28, 0.14), (0.065, 0.038, 0.024), (0.96, 0.90, 0.72), False, False, False, 102),
        ("circle",   "starburst",  "LOUNGE",     "VIP • CREDITS",             (0.98, 0.76, 0.28), (0.26, 0.80, 0.86), (0.032, 0.048, 0.062), (0.90, 0.42, 0.18), False, False, False, 103),
        ("shield",   "hutt_crest", "HUTT CARTEL","PROMENADE",                 (0.96, 0.72, 0.22), (0.24, 0.78, 0.66), (0.044, 0.052, 0.036), (0.92, 0.52, 0.18), False, False, False, 104),
        # Row 1: Exchange, Starport, Swoop & Czerka Tech
        ("notched",  "reticle",    "BOUNTY",     "EXCHANGE • TARGETS",        (0.24, 0.86, 0.92), (0.96, 0.72, 0.22), (0.026, 0.056, 0.072), (0.92, 0.38, 0.18), False, False, False, 105),
        ("panel",    "starship",   "DOCK 301",   "STARPORT • CUSTOMS",        (0.36, 0.84, 0.94), (0.95, 0.62, 0.18), (0.028, 0.052, 0.070), (0.92, 0.84, 0.64), False, True,  False, 106),
        ("slanted",  "swoop",      "SWOOP",      "ARENA • LIVE BETS",         (0.98, 0.46, 0.16), (0.98, 0.78, 0.22), (0.066, 0.034, 0.024), (0.32, 0.80, 0.88), False, False, False, 107),
        ("notched",  "droid_cog",  "DROIDS",     "SHIP PARTS • CZERKA",       (0.32, 0.82, 0.88), (0.90, 0.54, 0.20), (0.032, 0.052, 0.062), (0.92, 0.88, 0.76), False, False, False, 108),
        # Row 2: Poor / Reclaimed Sprawl, Refugee Bazaar & Docks
        ("riveted",  "fuel_drums", "FUEL DOCKS", "VOGGA FREIGHT • BAY",       (0.96, 0.60, 0.18), (0.82, 0.32, 0.14), (0.060, 0.036, 0.024), (0.94, 0.76, 0.34), True,  True,  False, 109),
        ("panel",    "scales",     "BAZAAR",     "BLACK MARKET • TRADE",      (0.94, 0.64, 0.22), (0.30, 0.76, 0.72), (0.054, 0.040, 0.030), (0.88, 0.44, 0.18), True,  False, False, 110),
        ("octagon",  "medical",    "MED STIMS",  "KOLTO • CLINIC",            (0.26, 0.88, 0.74), (0.88, 0.94, 0.90), (0.024, 0.062, 0.058), (0.28, 0.76, 0.86), False, False, False, 111),
        ("riveted",  "wrench",     "SALVAGE",    "SCRAP • REPAIRS",           (0.92, 0.50, 0.16), (0.96, 0.78, 0.36), (0.058, 0.036, 0.024), (0.78, 0.34, 0.14), True,  False, False, 112),
        # Row 3: Jekk'Jekk Tarr Hazmat + Borderless Ticker + Circular Holo-Beacon
        ("panel",    "breather",   "JEKK JEKK",  "ALIENS ONLY • LOUNGE",      (0.22, 0.90, 0.46), (0.94, 0.64, 0.14), (0.024, 0.064, 0.036), (0.86, 0.86, 0.44), False, False, True,  113),
        ("octagon",  "biohazard",  "TOXIC GAS",  "BREATHER REQUIRED",         (0.26, 0.92, 0.50), (0.90, 0.34, 0.14), (0.026, 0.062, 0.036), (0.94, 0.70, 0.16), False, False, False, 114),
        ("ticker",   "starburst",  "NAR SHADDAA • HUTT SPACE • CREDITS", "",  (0.98, 0.74, 0.24), (0.26, 0.84, 0.90), (0.038, 0.036, 0.044), (0.90, 0.36, 0.16), False, False, False, 115),
        ("circle",   "reticle",    "SECTOR 301", "HUTT SPACE",                (0.98, 0.74, 0.24), (0.28, 0.84, 0.90), (0.030, 0.046, 0.058), (0.92, 0.46, 0.18), False, False, False, 116),
    ]

    for idx, spec in enumerate(tiles):
        r, c = divmod(idx, 4)
        # Pre-compress icon horizontally on wide (~2:1) horizontal marquees so circles/emblems
        # render 100% geometrically circular in 3D, while 1:1 medallions/shields/biohazard stay 1.0!
        shape_i, icon_i = spec[0], spec[1]
        ax_i = 1.0 if (shape_i in ("circle", "shield", "ticker") or (shape_i == "octagon" and icon_i == "biohazard")) else 2.0
        atlas[r * T : (r + 1) * T, c * T : (c + 1) * T] = _compose_varied_sign_tile(T, *spec, aspect_x=ax_i)

    save_png(tex_dir / "pr_nar_signs_atlas.png", atlas)


def generate_nar_vert_signs(tex_dir: Path) -> None:
    """2048x1024 atlas of 8 distinct vertical hanging SWTOR Aurebesh street banners (256x1024 each)."""
    SW, SH = 256, 1024
    atlas = np.zeros((SH, SW * 8, 4), dtype=np.float32)
    # (word, icon, bottom_style, c_primary, c_accent, c_bg, worn)
    specs = [
        ("CANTINA",  "chalice",    "swallowtail", (0.98, 0.74, 0.24), (0.88, 0.30, 0.16), (0.064, 0.036, 0.024), False),
        ("PAZAAK",   "pazaak",     "chamfer",     (1.00, 0.80, 0.26), (0.90, 0.28, 0.14), (0.062, 0.036, 0.024), False),
        ("EXCHANGE", "reticle",    "notched",     (0.24, 0.86, 0.92), (0.94, 0.70, 0.22), (0.026, 0.056, 0.072), False),
        ("STARPORT", "starship",   "arrow",       (0.36, 0.84, 0.94), (0.95, 0.62, 0.18), (0.028, 0.052, 0.070), False),
        ("BAZAAR",   "scales",     "swallowtail", (0.94, 0.64, 0.22), (0.30, 0.76, 0.72), (0.054, 0.038, 0.028), True),
        ("SALVAGE",  "wrench",     "riveted",     (0.95, 0.56, 0.18), (0.82, 0.32, 0.14), (0.058, 0.036, 0.024), True),
        ("MED BAY",  "medical",    "chamfer",     (0.26, 0.88, 0.74), (0.88, 0.94, 0.90), (0.024, 0.060, 0.056), False),
        ("HAZARD",   "biohazard",  "caution",     (0.24, 0.90, 0.48), (0.94, 0.62, 0.14), (0.026, 0.064, 0.038), False),
    ]
    yy, xx = np.mgrid[0:SH, 0:SW].astype(np.float32)
    u = (xx + 0.5) / float(SW)
    v = 1.0 - (yy + 0.5) / float(SH)
    scan = 0.85 + 0.15 * np.sin(v * math.tau * 180.0)

    for idx, (word, icon, bstyle, c_p, c_a, c_bg, worn) in enumerate(specs):
        strip = np.zeros((SH, SW, 4), dtype=np.float32)
        for ch in range(3):
            strip[:, :, ch] = c_bg[ch]

        # Distinct pennant silhouette alpha cutout per banner style!
        in_x = (u > 0.05) & (u < 0.95)
        if bstyle == "swallowtail":
            # V-notched swallowtail bottom pennant
            in_y = (v < 0.975) & (v > (0.03 + 0.075 * (1.0 - np.abs(u - 0.5) * 2.2)))
        elif bstyle == "arrow":
            # Pointed downward docking arrow pennant
            in_y = (v < 0.975) & (v > (0.02 + 0.095 * np.abs(u - 0.5) * 2.1))
        elif bstyle == "chamfer":
            in_y = (v < 0.975) & (v > 0.025) & ((np.abs(u - 0.5) + np.maximum(0.0, 0.08 - v) * 2.5) < 0.47)
        else:
            in_y = (v < 0.975) & (v > 0.025)
        sil = (in_x & in_y).astype(np.float32)

        rails = ((np.abs(u - 0.095) < 0.026) | (np.abs(u - 0.905) < 0.026)) & in_y
        top_cap = (v > 0.935) & (v < 0.972) & in_x
        bot_motif = np.zeros((SH, SW), dtype=np.float32)
        if bstyle == "caution":
            bot_motif = ((((u * 6.0 + v * 16.0) % 1.0) < 0.48) & ((v > 0.93) | (v < 0.08)) & in_x & in_y).astype(np.float32)
        elif bstyle == "arrow":
            for vy_a in (0.12, 0.075):
                d_a = np.abs((v - vy_a) - np.abs(u - 0.5) * 0.14)
                bot_motif = np.maximum(bot_motif, ((d_a < 0.008) & (np.abs(u - 0.5) < 0.30)).astype(np.float32))
        else:
            bot_motif = ((v > 0.04) & (v < 0.068) & in_x & in_y).astype(np.float32)

        # Crisp Star Wars vector emblem at top of banner!
        ip, ia = _draw_icon(icon, SH, SW, 0.50, 0.855, 0.32)
        v_bot_txt = 0.18 if bstyle == "arrow" else 0.12
        txt = render_aurebesh_text(SH, SW, word, 0.19, 0.81, v_bot_txt, 0.76, stroke_frac=0.088, vertical=True)
        txt_halo = _separable_blur(txt, radius=4, wrap_x=False)
        for ch in range(3):
            strip[:, :, ch] += (rails.astype(np.float32) * 0.75 + top_cap.astype(np.float32) * 0.90 + bot_motif * 0.88) * c_a[ch]
            strip[:, :, ch] += ip * c_p[ch] * 0.92 + ia * c_a[ch] * 0.86
            strip[:, :, ch] += txt_halo * c_p[ch] * 0.38 + txt * (c_p[ch] * 0.94 + 0.12)
        strip[:, :, :3] *= scan[:, :, None]
        if worn:
            gr = _fbm(SH, SW, 919 + idx * 17, octaves=4, base_div=24, tile_x=False)
            strip[:, :, :3] *= (0.76 + 0.28 * gr[:, :, None])
        strip[:, :, :3] = np.clip(strip[:, :, :3] * sil[:, :, None], 0.0, 0.94)
        strip[:, :, 3] = sil * 0.92
        atlas[:, idx * SW : (idx + 1) * SW] = strip

    save_png(tex_dir / "pr_nar_vert_signs.png", atlas)


# ---------------------------------------------------------------------------
# 3. Realistic Star Wars Airspeeder Traffic Lane Ribbons (2048x512)
# ---------------------------------------------------------------------------

def generate_nar_traffic_lanes(tex_dir: Path) -> None:
    """
    2048x512 horizontally tileable additive traffic ribbon texture:
    Warm incandescent white/gold headlights flowing right + deep crimson-red/amber taillights
    flowing left across 7 staggered sky-lane tiers (ZERO neon rainbow streaks!).
    """
    W, H = 2048, 512
    yy, xx = np.mgrid[0:H, 0:W].astype(np.float32)
    u = xx / float(W)
    v = yy / float(H)
    lane = np.zeros((H, W, 4), dtype=np.float32)

    # (v_center, head_u, trail_len, direction +1/-1, sigma_y, rgb_core, rgb_tail, strength)
    trails = [
        # Lane 1 (upper forward headlights -> right)
        (0.11, 0.18, 0.16, +1, 0.0065, (1.00, 0.96, 0.84), (0.96, 0.76, 0.42), 0.78),
        (0.12, 0.64, 0.13, +1, 0.0055, (1.00, 0.94, 0.78), (0.94, 0.72, 0.36), 0.65),
        # Lane 2 (opposing crimson taillights -> left)
        (0.22, 0.36, 0.19, -1, 0.0070, (1.00, 0.42, 0.24), (0.88, 0.16, 0.10), 0.80),
        (0.23, 0.84, 0.15, -1, 0.0058, (0.98, 0.36, 0.20), (0.84, 0.14, 0.08), 0.68),
        # Lane 3 (mid dense forward headlights -> right)
        (0.36, 0.08, 0.14, +1, 0.0062, (1.00, 0.95, 0.82), (0.94, 0.74, 0.40), 0.74),
        (0.37, 0.48, 0.20, +1, 0.0075, (1.00, 0.96, 0.86), (0.95, 0.76, 0.44), 0.84),
        (0.35, 0.79, 0.11, +1, 0.0050, (0.84, 0.92, 0.98), (0.48, 0.70, 0.82), 0.50),  # occasional freighter ion glow
        # Lane 4 (mid-lower opposing taillights -> left)
        (0.51, 0.24, 0.18, -1, 0.0072, (1.00, 0.45, 0.24), (0.90, 0.18, 0.10), 0.82),
        (0.50, 0.66, 0.16, -1, 0.0060, (1.00, 0.56, 0.26), (0.86, 0.26, 0.12), 0.70),
        (0.52, 0.94, 0.12, -1, 0.0052, (0.98, 0.38, 0.18), (0.82, 0.14, 0.08), 0.60),
        # Lane 5 (lower forward headlights -> right)
        (0.66, 0.30, 0.17, +1, 0.0068, (1.00, 0.93, 0.78), (0.94, 0.70, 0.34), 0.76),
        (0.67, 0.74, 0.15, +1, 0.0060, (1.00, 0.96, 0.84), (0.92, 0.72, 0.38), 0.68),
        # Lane 6 (deep chasm crimson/amber taillights -> left)
        (0.79, 0.14, 0.20, -1, 0.0074, (1.00, 0.44, 0.22), (0.86, 0.16, 0.10), 0.78),
        (0.80, 0.56, 0.16, -1, 0.0062, (0.98, 0.52, 0.24), (0.82, 0.22, 0.10), 0.66),
        # Lane 7 (faint deep-chasm shuttle streak -> right)
        (0.89, 0.42, 0.14, +1, 0.0055, (0.98, 0.88, 0.68), (0.88, 0.62, 0.28), 0.58),
        (0.88, 0.88, 0.12, +1, 0.0050, (0.82, 0.90, 0.96), (0.44, 0.64, 0.78), 0.44),
    ]

    for vc, hu, tlen, d, sig_y, c_head, c_tail, strength in trails:
        # Wrapped distance behind the vehicle head along direction `d`
        if d > 0:
            behind = (hu - u) % 1.0
        else:
            behind = (u - hu) % 1.0
        # Smooth continuous headlight/taillight core + smoothly tapered wake (ZERO 1px step cliff!)
        du_wrap = ((u - hu + 0.5) % 1.0) - 0.5
        head_spot = np.exp(-((du_wrap / 0.0075) ** 2))
        # Smoothly ramp wake in over 0.006 behind head so it joins the core seamlessly with zero seam
        tail_ramp = np.clip(behind / 0.006, 0.0, 1.0)
        tail_ramp = tail_ramp * tail_ramp * (3.0 - 2.0 * tail_ramp)
        tail_decay = np.where(behind <= tlen, np.maximum(1.0 - behind / tlen, 0.0) ** 2.15, 0.0)
        tail_f = tail_ramp * tail_decay * 0.65

        vy_core = np.exp(-(((v - vc) / sig_y) ** 2))
        vy_halo = np.exp(-(((v - vc) / (sig_y * 2.6)) ** 2)) * 0.22
        prof_y = np.clip(vy_core + vy_halo, 0.0, 1.0)

        h_int = head_spot * prof_y * strength
        t_int = tail_f * prof_y * strength
        for ch in range(3):
            lane[:, :, ch] += h_int * c_head[ch] + t_int * c_tail[ch]
        lane[:, :, 3] = np.maximum(lane[:, :, 3], (h_int + t_int) * 0.90)

    # Single soft-shoulder compression AFTER accumulating all lanes (silky smooth, zero clipping!)
    peak_rgb = np.max(lane[:, :, :3], axis=-1, keepdims=True)
    lane[:, :, :3] = lane[:, :, :3] / (1.0 + 0.20 * peak_rgb)
    # Smooth top & bottom vertical fade so rings have zero hard edge cutoff
    edge_y = np.clip(np.minimum(v, 1.0 - v) / 0.08, 0.0, 1.0)
    lane[:, :, :3] = np.clip(lane[:, :, :3] * edge_y[:, :, None], 0.0, 0.94)
    lane[:, :, 3] = np.clip(lane[:, :, 3] * edge_y, 0.0, 0.94)
    save_png(tex_dir / "pr_nar_traffic_lanes.png", lane)


def generate_all_textures(tex_dir: Path) -> None:
    print("Generating lore-accurate Nar Shaddaa textures...")
    generate_nar_skyline(tex_dir)
    print(f"  wrote pr_nar_skyline.png ({(tex_dir / 'pr_nar_skyline.png').stat().st_size / 1024:.1f} KB)")
    generate_nar_signs_atlas(tex_dir)
    print(f"  wrote pr_nar_signs_atlas.png ({(tex_dir / 'pr_nar_signs_atlas.png').stat().st_size / 1024:.1f} KB)")
    generate_nar_vert_signs(tex_dir)
    print(f"  wrote pr_nar_vert_signs.png ({(tex_dir / 'pr_nar_vert_signs.png').stat().st_size / 1024:.1f} KB)")
    generate_nar_traffic_lanes(tex_dir)
    print(f"  wrote pr_nar_traffic_lanes.png ({(tex_dir / 'pr_nar_traffic_lanes.png').stat().st_size / 1024:.1f} KB)")


# ---------------------------------------------------------------------------
# 4. Blender 4.5 High-Craft PBR `.glb` Builders (All 9 Nar Shaddaa Props!)
# ---------------------------------------------------------------------------

def _build_all_blender_models(models_dir: Path) -> None:
    import bmesh
    import bpy
    from mathutils import Euler, Matrix, Vector

    def clear_scene() -> None:
        bpy.ops.wm.read_factory_settings(use_empty=True)

    def write_and_pack(name: str, arr: np.ndarray, tmp_dir: Path, non_color: bool = False) -> bpy.types.Image:
        p = tmp_dir / f"{name}.png"
        save_png(p, arr, compress_level=6)
        img = bpy.data.images.load(str(p), check_existing=False)
        img.name = name
        img.colorspace_settings.name = "Non-Color" if non_color else "sRGB"
        img.pack()
        return img

    def make_pbr_mat(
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

        tex_b = nt.nodes.new("ShaderNodeTexImage")
        tex_b.image = write_and_pack(f"{name}_base", albedo, tmp_dir, non_color=False)
        nt.links.new(tex_b.outputs["Color"], bsdf.inputs["Base Color"])
        if alpha_mode == "BLEND":
            mat.blend_method = "BLEND"
            nt.links.new(tex_b.outputs["Alpha"], bsdf.inputs["Alpha"])
        elif alpha_mode == "CLIP":
            mat.blend_method = "CLIP"
            mat.alpha_threshold = 0.45
            nt.links.new(tex_b.outputs["Alpha"], bsdf.inputs["Alpha"])

        if orm is not None:
            tex_o = nt.nodes.new("ShaderNodeTexImage")
            tex_o.image = write_and_pack(f"{name}_orm", orm, tmp_dir, non_color=True)
            sep = nt.nodes.new("ShaderNodeSeparateColor")
            nt.links.new(tex_o.outputs["Color"], sep.inputs["Color"])
            nt.links.new(sep.outputs["Green"], bsdf.inputs["Roughness"])
            nt.links.new(sep.outputs["Blue"], bsdf.inputs["Metallic"])
        else:
            bsdf.inputs["Metallic"].default_value = metallic
            bsdf.inputs["Roughness"].default_value = roughness

        if normal is not None:
            tex_n = nt.nodes.new("ShaderNodeTexImage")
            tex_n.image = write_and_pack(f"{name}_nrm", normal, tmp_dir, non_color=True)
            nmap = nt.nodes.new("ShaderNodeNormalMap")
            nmap.inputs["Strength"].default_value = 1.0
            nt.links.new(tex_n.outputs["Color"], nmap.inputs["Color"])
            nt.links.new(nmap.outputs["Normal"], bsdf.inputs["Normal"])

        if emissive is not None:
            tex_e = nt.nodes.new("ShaderNodeTexImage")
            tex_e.image = write_and_pack(f"{name}_em", emissive, tmp_dir, non_color=False)
            nt.links.new(tex_e.outputs["Color"], bsdf.inputs["Emission Color"])
            bsdf.inputs["Emission Strength"].default_value = min(float(emissive_strength), 0.72)
        return mat

    # Lean 512px PBR textures cached on disk in tmp_dir across all 9 model builds for speed
    tex_cache: dict[str, tuple[np.ndarray, np.ndarray | None, np.ndarray | None, np.ndarray | None]] = {}

    def init_texture_arrays() -> None:
        # Lean 256px tiled PBR maps keep every .glb crisp yet ultra-fast (<2s module loads!)
        # while hero Aurebesh signage & billboard panels stay razor-sharp 512px.
        S = 256
        yy, xx = np.mgrid[0:S, 0:S].astype(np.float32) / float(S)
        n1 = _fbm(S, S, 11, 5, base_div=16)
        n2 = _fbm(S, S, 37, 4, base_div=12)
        brush = np.mean(np.stack([np.roll(_fbm(S, S, 19, 3, base_div=16), k, axis=1) for k in (-4, -2, 0, 2, 4)]), axis=0)
        seams = np.maximum(
            (np.abs((xx * 2.0) % 1.0 - 0.5) > 0.486).astype(np.float32),
            (np.abs((yy * 2.0) % 1.0 - 0.5) > 0.486).astype(np.float32),
        )
        lx, ly = (xx * 2.0) % 1.0, (yy * 2.0) % 1.0
        rivets = np.zeros((S, S), dtype=np.float32)
        for rx in (0.06, 0.94):
            for ry in (0.06, 0.94):
                rivets = np.maximum(rivets, np.clip(1.0 - np.sqrt((lx - rx) ** 2 + (ly - ry) ** 2) / 0.022, 0.0, 1.0))
        grime = np.clip((n1 - 0.45) * 2.2, 0.0, 1.0)
        h_steel = np.clip(0.54 + 0.10 * brush + 0.08 * n1 - 0.40 * seams + 0.24 * rivets, 0.0, 1.0)

        # 1. Weathered Hutt-Space Durasteel (warm slate-gunmetal with subtle oil grime)
        al_steel = np.stack([
            0.30 + 0.14 * brush + 0.06 * grime - 0.12 * seams,
            0.31 + 0.14 * brush + 0.04 * grime - 0.12 * seams,
            0.33 + 0.15 * brush + 0.02 * grime - 0.12 * seams,
        ], axis=-1)
        orm_steel = np.stack([
            np.clip(1.0 - 0.42 * seams - 0.16 * grime, 0.30, 1.0),
            np.clip(0.32 + 0.24 * (1.0 - brush) + 0.22 * grime + 0.20 * seams, 0.18, 0.88),
            np.clip(0.82 - 0.30 * seams - 0.18 * grime, 0.25, 0.95),
        ], axis=-1)
        tex_cache["durasteel"] = (np.clip(al_steel, 0, 1), height_to_normal(h_steel, 3.0), orm_steel, None)

        # 2. Dark Forged Chassis Gunmetal (deep charcoal-bronze alloy)
        al_dark = np.stack([
            0.13 + 0.08 * n1 + 0.04 * brush - 0.05 * seams,
            0.135 + 0.08 * n1 + 0.04 * brush - 0.05 * seams,
            0.155 + 0.08 * n1 + 0.04 * brush - 0.05 * seams,
        ], axis=-1)
        orm_dark = np.stack([
            np.clip(0.88 - 0.32 * seams, 0.38, 1.0),
            np.clip(0.38 + 0.24 * (1.0 - n1), 0.20, 0.82),
            np.clip(0.76 - 0.20 * seams, 0.35, 0.92),
        ], axis=-1)
        tex_cache["dark_alloy"] = (np.clip(al_dark, 0, 1), height_to_normal(h_steel * 0.7 + n2 * 0.3, 2.4), orm_dark, None)

        # 3. Brushed Hutt-Space Brass / Burnished Bronze Trim
        al_brass = np.stack([
            0.74 + 0.14 * brush - 0.14 * grime,
            0.53 + 0.12 * brush - 0.12 * grime,
            0.22 + 0.08 * brush - 0.06 * grime,
        ], axis=-1)
        orm_brass = np.stack([
            np.clip(0.90 - 0.22 * grime, 0.45, 1.0),
            np.clip(0.24 + 0.26 * grime, 0.16, 0.65),
            np.clip(0.90 - 0.16 * grime, 0.55, 0.96),
        ], axis=-1)
        tex_cache["brass"] = (np.clip(al_brass, 0, 1), height_to_normal(0.5 + 0.18 * brush - 0.12 * grime, 2.0), orm_brass, None)

        # 4. Corroded Industrial Plating + Hazard Chevrons (for vent stacks & reclaimed cargo)
        haz = ((yy > 0.14) & (yy < 0.27)).astype(np.float32)
        chev = ((((xx + yy) * 10.0) % 1.0) < 0.50).astype(np.float32)
        rust = np.clip((n2 - 0.46) * 2.4, 0.0, 1.0)
        al_ind = np.stack([
            (0.24 + 0.22 * rust + 0.06 * brush) * (1.0 - haz) + haz * (0.82 * chev + 0.09 * (1.0 - chev)),
            (0.23 + 0.09 * rust + 0.06 * brush) * (1.0 - haz) + haz * (0.54 * chev + 0.09 * (1.0 - chev)),
            (0.21 + 0.03 * rust + 0.05 * brush) * (1.0 - haz) + haz * (0.10 * chev + 0.09 * (1.0 - chev)),
        ], axis=-1) * (1.0 - 0.18 * seams[:, :, None])
        orm_ind = np.stack([
            np.clip(0.92 - 0.35 * seams, 0.32, 1.0),
            np.clip(0.50 + 0.32 * rust + 0.18 * haz, 0.26, 0.92),
            np.clip(0.52 * (1.0 - rust) * (1.0 - haz), 0.05, 0.72),
        ], axis=-1)
        tex_cache["industrial"] = (np.clip(al_ind, 0, 1), height_to_normal(h_steel * 0.75 + rust * 0.25, 3.2), orm_ind, None)

        # 5. Reclaimed Corrugated Scrap Sheet Metal (weathered oxide-brown + galvanized patches)
        corr = np.sin(xx * math.tau * 26.0) * 0.5 + 0.5
        patch_m = (((xx > 0.48) & (yy > 0.44)) | ((xx < 0.36) & (yy < 0.38))).astype(np.float32)
        al_corr = np.stack([
            0.28 + 0.26 * rust + 0.07 * corr + 0.10 * patch_m,
            0.22 + 0.11 * rust + 0.06 * corr + 0.09 * patch_m,
            0.18 + 0.05 * rust + 0.05 * corr + 0.08 * patch_m,
        ], axis=-1)
        orm_corr = np.stack([
            np.clip(0.86 - 0.26 * (1.0 - corr), 0.38, 1.0),
            np.clip(0.62 + 0.28 * rust, 0.34, 0.96),
            np.clip(0.55 * (1.0 - rust) + 0.15 * patch_m, 0.08, 0.80),
        ], axis=-1)
        tex_cache["corrugated"] = (np.clip(al_corr, 0, 1), height_to_normal(corr * 0.72 + rust * 0.28, 3.8), orm_corr, None)

        # 6. Patched Oiled Canvas Tarp (reclaimed Hutt-Space ochre/burnt-sienna awning cloth)
        weave = (np.sin(xx * math.tau * 64.0) * np.sin(yy * math.tau * 64.0)) * 0.04
        stripe = ((np.abs(yy - 0.14) < 0.045) | (np.abs(yy - 0.86) < 0.045)).astype(np.float32)
        al_tarp = np.stack([
            (0.42 + 0.14 * n1 - 0.12 * grime + weave) * (1.0 - stripe) + 0.68 * stripe,
            (0.28 + 0.09 * n1 - 0.10 * grime + weave) * (1.0 - stripe) + 0.42 * stripe,
            (0.17 + 0.06 * n1 - 0.06 * grime + weave) * (1.0 - stripe) + 0.16 * stripe,
        ], axis=-1)
        orm_tarp = np.stack([
            np.clip(0.88 - 0.20 * grime, 0.45, 1.0),
            np.clip(0.82 + 0.14 * grime, 0.68, 0.98),
            np.full((S, S), 0.02, dtype=np.float32),
        ], axis=-1)
        tex_cache["canvas_tarp"] = (np.clip(al_tarp, 0, 1), height_to_normal(0.5 + weave * 3.0 + n1 * 0.3, 2.2), orm_tarp, None)

        # 7. Sleek Airspeeder Hull Paint (deep metallic crimson-slate & brushed gunmetal trim)
        al_spd = np.stack([
            0.34 + 0.10 * brush - 0.08 * seams,
            0.16 + 0.06 * brush - 0.05 * seams,
            0.14 + 0.06 * brush - 0.05 * seams,
        ], axis=-1)
        orm_spd = np.stack([
            np.clip(0.95 - 0.32 * seams, 0.45, 1.0),
            np.clip(0.26 + 0.14 * (1.0 - brush), 0.16, 0.52),
            np.clip(0.74 - 0.20 * seams, 0.40, 0.90),
        ], axis=-1)
        tex_cache["speeder_hull"] = (np.clip(al_spd, 0, 1), height_to_normal(h_steel, 2.2), orm_spd, None)

        # 8. Dark Tinted Transparisteel Cockpit Canopy (subtle micro-wear & polish variation)
        al_glass = np.stack([
            np.clip(0.045 + 0.025 * brush + 0.015 * n1, 0.0, 1.0),
            np.clip(0.075 + 0.030 * brush + 0.018 * n1, 0.0, 1.0),
            np.clip(0.105 + 0.035 * brush + 0.022 * n1, 0.0, 1.0),
        ], axis=-1)
        orm_glass = np.stack([
            np.clip(0.94 + 0.06 * n1, 0.85, 1.0),
            np.clip(0.08 + 0.12 * (1.0 - brush) + 0.06 * grime, 0.06, 0.28),
            np.clip(0.16 + 0.10 * brush, 0.10, 0.30),
        ], axis=-1)
        nrm_glass = height_to_normal(0.5 + 0.12 * brush + 0.10 * n1, 1.6)
        tex_cache["canopy_glass"] = (al_glass, nrm_glass, orm_glass, None)

        # 9. Copper / Insulated Fuel & Power Conduit
        al_copper = np.stack([
            0.58 + 0.14 * brush - 0.18 * grime,
            0.30 + 0.08 * brush - 0.10 * grime,
            0.18 + 0.05 * brush - 0.06 * grime,
        ], axis=-1)
        orm_copper = np.stack([
            np.clip(0.88 - 0.25 * grime, 0.45, 1.0),
            np.clip(0.32 + 0.28 * grime, 0.18, 0.72),
            np.clip(0.84 - 0.22 * grime, 0.45, 0.94),
        ], axis=-1)
        tex_cache["copper"] = (np.clip(al_copper, 0, 1), height_to_normal(0.5 + 0.2 * brush, 2.0), orm_copper, None)

        # 10. Analog Pressure Gauge Dial Face
        rc = np.sqrt((xx - 0.5) ** 2 + (yy - 0.5) ** 2)
        dial_bg = np.where(rc < 0.42, 0.85, 0.14)
        ticks = ((rc > 0.30) & (rc < 0.40) & (np.abs(np.sin(np.arctan2(yy - 0.5, xx - 0.5) * 8.0)) > 0.85)).astype(np.float32)
        needle = ((rc < 0.34) & (np.abs((xx - 0.5) * 0.82 - (yy - 0.5) * 0.57) < 0.022) & ((xx - 0.5) * 0.57 + (yy - 0.5) * 0.82 > -0.04)).astype(np.float32)
        red_zone = ((rc > 0.28) & (rc < 0.40) & (xx > 0.55) & (yy < 0.48)).astype(np.float32)
        al_gauge = np.stack([
            np.clip(dial_bg * (1.0 - ticks * 0.75) * (1.0 - needle * 0.8) + red_zone * 0.85, 0, 1),
            np.clip(dial_bg * 0.94 * (1.0 - ticks * 0.75) * (1.0 - needle * 0.85) * (1.0 - red_zone * 0.7), 0, 1),
            np.clip(dial_bg * 0.80 * (1.0 - ticks * 0.75) * (1.0 - needle * 0.85) * (1.0 - red_zone * 0.8), 0, 1),
        ], axis=-1)
        bezel_rim = (rc >= 0.42).astype(np.float32)
        nrm_gauge = height_to_normal(0.45 + 0.40 * bezel_rim + 0.10 * n1, 2.4)
        orm_gauge = np.stack([
            np.clip(0.86 + 0.14 * (1.0 - bezel_rim), 0.55, 1.0),
            np.clip(0.14 + 0.34 * bezel_rim + 0.12 * n1, 0.10, 0.65),
            np.clip(0.08 + 0.72 * bezel_rim, 0.05, 0.85),
        ], axis=-1)
        tex_cache["gauge_dial"] = (al_gauge, nrm_gauge, orm_gauge, al_gauge * 0.35)

        # 11. Emissive Prop Faces (Crisp Canon Aurebesh + Star Wars Iconography!)
        # Marquee face (Cantina / Juma Juice Chalice, Hutt Gold + Crimson-Amber, 3.16x0.94m face -> aspect_x=2.6)
        mf = _compose_varied_sign_tile(512, "panel", "chalice", "CANTINA", "JUMA JUICE • CREDITS", (0.98, 0.74, 0.24), (0.88, 0.32, 0.16), (0.055, 0.032, 0.022), (0.96, 0.56, 0.22), aspect_x=2.6)[:, :, :3]
        tex_cache["marquee_face"] = (mf, None, None, mf)

        # Holo billboard translucent face (Swoop Arena / Exchange Holo-Teal & Gold, BLEND, 4.16x1.72m -> aspect_x=2.2)
        bf_rgba = _compose_varied_sign_tile(512, "notched", "swoop", "SWOOP", "PROMENADE • LIVE BETS", (0.26, 0.86, 0.92), (0.96, 0.72, 0.24), (0.02, 0.04, 0.055), (0.98, 0.48, 0.18), aspect_x=2.2)
        bf_rgb = bf_rgba[:, :, :3]
        bf_alpha = np.clip(bf_rgba[:, :, 3:4] * (0.28 + 0.76 * np.max(bf_rgb, axis=-1, keepdims=True)), 0.0, 0.92)
        tex_cache["billboard_holo"] = (np.concatenate([bf_rgb, bf_alpha], axis=-1), None, None, bf_rgb)

        # Vertical pillar holo-fin face (BLEND translucent golden-teal vertical Aurebesh)
        pf_txt = render_aurebesh_text(512, 256, "HUTT", 0.18, 0.82, 0.10, 0.90, stroke_frac=0.09, vertical=True)
        pf_halo = _separable_blur(pf_txt, radius=4, wrap_x=False)
        py_p, px_p = np.mgrid[0:512, 0:256].astype(np.float32)
        pu_p, pv_p = px_p / 256.0, 1.0 - py_p / 512.0
        p_rail = ((np.abs(pu_p - 0.09) < 0.035) | (np.abs(pu_p - 0.91) < 0.035) | (pv_p > 0.94) | (pv_p < 0.06)).astype(np.float32)
        p_scan = 0.84 + 0.16 * np.sin(pv_p * math.tau * 90.0)
        pf_rgb = np.stack([
            (0.06 + p_rail * 0.26 + pf_halo * 0.45 + pf_txt * 0.98) * p_scan,
            (0.10 + p_rail * 0.82 + pf_halo * 0.34 + pf_txt * 0.74) * p_scan,
            (0.12 + p_rail * 0.88 + pf_halo * 0.12 + pf_txt * 0.24) * p_scan,
        ], axis=-1)
        pf_rgb = np.clip(pf_rgb, 0, 1)
        pf_a = np.clip(0.18 + p_rail * 0.65 + pf_txt * 0.78, 0.0, 0.94)[:, :, None]
        tex_cache["pillar_holo"] = (np.concatenate([pf_rgb, pf_a], axis=-1), None, None, pf_rgb)

        # Bounty terminal diagnostic display (Crisp Exchange Bounty Target Screen)
        bt_rgb = _compose_varied_sign_tile(512, "notched", "reticle", "BOUNTY", "EXCHANGE • ACTIVE", (0.98, 0.74, 0.24), (0.24, 0.84, 0.90), (0.03, 0.05, 0.06), (0.92, 0.38, 0.18))[:, :, :3]
        tex_cache["bounty_screen"] = (bt_rgb, None, None, bt_rgb)

        # Rotating bounty kiosk holo-collar (BLEND translucent gold & holo-teal Aurebesh ring)
        hk_txt = render_aurebesh_text(256, 512, "EXCHANGE • BOUNTY", 0.04, 0.96, 0.26, 0.74, stroke_frac=0.075, vertical=False)
        hk_halo = _separable_blur(hk_txt, radius=3, wrap_x=True)
        hy_k, hx_k = np.mgrid[0:256, 0:512].astype(np.float32)
        hv_k = 1.0 - hy_k / 256.0
        hk_rail = ((np.abs(hv_k - 0.12) < 0.03) | (np.abs(hv_k - 0.88) < 0.03)).astype(np.float32)
        hk_scan = 0.84 + 0.16 * np.sin(hv_k * math.tau * 56.0)
        hk_rgb = np.stack([
            (0.06 + hk_rail * 0.94 + hk_halo * 0.18 + hk_txt * 0.30) * hk_scan,
            (0.14 + hk_rail * 0.68 + hk_halo * 0.42 + hk_txt * 0.88) * hk_scan,
            (0.18 + hk_rail * 0.22 + hk_halo * 0.46 + hk_txt * 0.94) * hk_scan,
        ], axis=-1)
        hk_rgb = np.clip(hk_rgb, 0, 1)
        hk_a = np.clip(0.14 + hk_rail * 0.72 + hk_txt * 0.82, 0.0, 0.92)[:, :, None]
        tex_cache["bounty_holo_ring"] = (np.concatenate([hk_rgb, hk_a], axis=-1), None, None, hk_rgb)

        # Reclaimed poor-sector weathered stall/gantry sign (~2.3:1 face -> aspect_x=2.1)
        rs_rgb = _compose_varied_sign_tile(512, "riveted", "wrench", "SALVAGE", "SECTOR 302 • FUEL", (0.96, 0.60, 0.20), (0.82, 0.34, 0.14), (0.055, 0.036, 0.024), (0.94, 0.76, 0.34), worn=True, aspect_x=2.1)[:, :, :3]
        tex_cache["reclaimed_sign"] = (rs_rgb, None, None, rs_rgb)

        # Clean solid emissive accents (lore-accurate warm tones, NO neon magenta!)
        for k, col in [
            ("em_gold", (0.98, 0.74, 0.24)),
            ("em_teal", (0.24, 0.84, 0.90)),
            ("em_amber", (0.98, 0.62, 0.18)),
            ("em_crimson", (0.96, 0.24, 0.14)),
            ("em_headlight", (1.00, 0.94, 0.78)),
            ("em_emerald", (0.24, 0.88, 0.46)),
        ]:
            arr = np.broadcast_to(np.array(col, dtype=np.float32), (32, 32, 3)).copy()
            tex_cache[k] = (arr, None, None, arr)

    def get_mats(tmp_dir: Path, names: list[str]) -> dict[str, bpy.types.Material]:
        out: dict[str, bpy.types.Material] = {}
        for k in names:
            al, nrm, orm, em = tex_cache[k]
            is_blend = al.shape[-1] == 4
            is_em = em is not None
            double_s = is_blend or k in ("canvas_tarp", "corrugated", "marquee_face", "reclaimed_sign", "bounty_screen")
            em_str = 0.70 if is_em else 0.0
            if k in ("em_headlight", "em_crimson"):
                em_str = 0.72
            elif k == "gauge_dial":
                em_str = 0.55
            out[k] = make_pbr_mat(
                f"pr_nar_mat_{k}",
                tmp_dir,
                albedo=al,
                normal=nrm,
                orm=orm,
                emissive=em,
                emissive_strength=em_str,
                metallic=0.08 if is_em else 0.35,
                roughness=0.20 if is_em else 0.45,
                alpha_mode="BLEND" if is_blend else "OPAQUE",
                double_sided=double_s,
            )
        return out

    # --- BMesh Sculpting Primitives (Clean Triangulated Outward-Normal Meshes) ---

    def ensure_positive_uvs(bm: bmesh.types.BMesh) -> None:
        uv_l = bm.loops.layers.uv.active
        if uv_l is None:
            return
        for face in bm.faces:
            loops = list(face.loops)
            if len(loops) < 3:
                continue
            area2 = 0.0
            for i in range(len(loops)):
                u0, v0 = loops[i][uv_l].uv
                u1, v1 = loops[(i + 1) % len(loops)][uv_l].uv
                area2 += u0 * v1 - u1 * v0
            if area2 < -1e-9:
                for loop in loops:
                    u, v = loop[uv_l].uv
                    loop[uv_l].uv = (-u, v)

    def auto_box_uv(bm: bmesh.types.BMesh, scale: float = 0.65) -> None:
        uv_l = bm.loops.layers.uv.verify()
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
                loop[uv_l].uv = (u, v)
        ensure_positive_uvs(bm)

    def merge_sub(parent: bmesh.types.BMesh, sub: bmesh.types.BMesh, recalc: bool = True) -> None:
        if recalc and len(sub.faces) > 2:
            bmesh.ops.recalc_face_normals(sub, faces=sub.faces)
        tmp = bpy.data.meshes.new("_tmp")
        sub.to_mesh(tmp)
        sub.free()
        parent.from_mesh(tmp)
        bpy.data.meshes.remove(tmp)

    def make_obj(name: str, bm: bmesh.types.BMesh, mat: bpy.types.Material, smooth: bool = False, recalc: bool = True) -> bpy.types.Object | None:
        if len(bm.verts) == 0 or len(bm.faces) == 0:
            bm.free()
            return None
        if recalc and len(bm.faces) > 2:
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

    def add_box(
        bm: bmesh.types.BMesh,
        center: tuple[float, float, float],
        size: tuple[float, float, float],
        bevel: float = 0.02,
        rot: tuple[float, float, float] = (0.0, 0.0, 0.0),
        uv_scale: float = 0.65,
    ) -> None:
        sub = bmesh.new()
        bmesh.ops.create_cube(sub, size=1.0)
        bmesh.ops.scale(sub, vec=Vector(size), verts=sub.verts)
        if bevel > 0.001:
            bmesh.ops.bevel(sub, geom=list(sub.edges), offset=min(bevel, min(size) * 0.28), segments=2, affect="EDGES")
        m = Matrix.Translation(Vector(center)) @ Euler(rot, "XYZ").to_matrix().to_4x4()
        bmesh.ops.transform(sub, matrix=m, verts=sub.verts)
        auto_box_uv(sub, scale=uv_scale)
        merge_sub(bm, sub)

    def add_tapered_box(
        bm: bmesh.types.BMesh,
        center: tuple[float, float, float],
        bot_xy: tuple[float, float],
        top_xy: tuple[float, float],
        height: float,
        rot: tuple[float, float, float] = (0.0, 0.0, 0.0),
        bevel: float = 0.015,
    ) -> None:
        sub = bmesh.new()
        bx, by = bot_xy[0] * 0.5, bot_xy[1] * 0.5
        tx, ty = top_xy[0] * 0.5, top_xy[1] * 0.5
        hz = height * 0.5
        v = [
            sub.verts.new(Vector((-bx, -by, -hz))), sub.verts.new(Vector((bx, -by, -hz))),
            sub.verts.new(Vector((bx, by, -hz))),   sub.verts.new(Vector((-bx, by, -hz))),
            sub.verts.new(Vector((-tx, -ty, hz))),  sub.verts.new(Vector((tx, -ty, hz))),
            sub.verts.new(Vector((tx, ty, hz))),    sub.verts.new(Vector((-tx, ty, hz))),
        ]
        sub.faces.new([v[3], v[2], v[1], v[0]])
        sub.faces.new([v[4], v[5], v[6], v[7]])
        sub.faces.new([v[0], v[1], v[5], v[4]])
        sub.faces.new([v[1], v[2], v[6], v[5]])
        sub.faces.new([v[2], v[3], v[7], v[6]])
        sub.faces.new([v[3], v[0], v[4], v[7]])
        if bevel > 0.001:
            bmesh.ops.bevel(sub, geom=list(sub.edges), offset=min(bevel, height * 0.22), segments=2, affect="EDGES")
        m = Matrix.Translation(Vector(center)) @ Euler(rot, "XYZ").to_matrix().to_4x4()
        bmesh.ops.transform(sub, matrix=m, verts=sub.verts)
        auto_box_uv(sub)
        merge_sub(bm, sub)

    def add_cyl(
        bm: bmesh.types.BMesh,
        center: tuple[float, float, float],
        r1: float,
        r2: float,
        depth: float,
        segs: int = 20,
        rot: tuple[float, float, float] = (0.0, 0.0, 0.0),
        cyl_uv: bool = False,
    ) -> None:
        sub = bmesh.new()
        bmesh.ops.create_cone(sub, cap_ends=True, cap_tris=True, segments=segs, radius1=r1, radius2=r2, depth=depth)
        if cyl_uv:
            uv_l = sub.loops.layers.uv.verify()
            hd = max(depth * 0.5, 1e-4)
            for f in sub.faces:
                for loop in f.loops:
                    co = loop.vert.co
                    loop[uv_l].uv = (0.5 + math.atan2(co.y, co.x) / math.tau, 0.5 + co.z / (2.0 * hd))
        m = Matrix.Translation(Vector(center)) @ Euler(rot, "XYZ").to_matrix().to_4x4()
        bmesh.ops.transform(sub, matrix=m, verts=sub.verts)
        if not cyl_uv:
            auto_box_uv(sub)
        merge_sub(bm, sub)

    def add_tube(bm: bmesh.types.BMesh, p0: tuple[float, float, float], p1: tuple[float, float, float], r: float, segs: int = 10) -> None:
        v0, v1 = Vector(p0), Vector(p1)
        d = v1 - v0
        L = d.length
        if L < 1e-5:
            return
        q = Vector((0, 0, 1)).rotation_difference(d.normalized())
        sub = bmesh.new()
        bmesh.ops.create_cone(sub, cap_ends=True, cap_tris=True, segments=segs, radius1=r, radius2=r, depth=L)
        bmesh.ops.transform(sub, matrix=Matrix.Translation((v0 + v1) * 0.5) @ q.to_matrix().to_4x4(), verts=sub.verts)
        auto_box_uv(sub)
        merge_sub(bm, sub)

    def add_catenary_cable(
        bm: bmesh.types.BMesh,
        p0: tuple[float, float, float],
        p1: tuple[float, float, float],
        sag: float,
        radius: float,
        steps: int = 12,
        segs: int = 8,
    ) -> None:
        v0, v1 = Vector(p0), Vector(p1)
        pts = []
        for i in range(steps + 1):
            t = i / float(steps)
            p = v0.lerp(v1, t)
            p.z -= sag * math.sin(t * math.pi)
            pts.append(p)
        # Sweep smooth tubular rings along path
        sub = bmesh.new()
        rings = []
        for i, p in enumerate(pts):
            if i == 0:
                tang = (pts[1] - pts[0]).normalized()
            elif i == len(pts) - 1:
                tang = (pts[-1] - pts[-2]).normalized()
            else:
                tang = (pts[i + 1] - pts[i - 1]).normalized()
            up_ref = Vector((0, 0, 1)) if abs(tang.z) < 0.9 else Vector((1, 0, 0))
            side = tang.cross(up_ref).normalized()
            up_v = side.cross(tang).normalized()
            ring = []
            for j in range(segs):
                a = (j / float(segs)) * math.tau
                ring.append(sub.verts.new(p + (side * math.cos(a) + up_v * math.sin(a)) * radius))
            rings.append(ring)
        for i in range(len(rings) - 1):
            for j in range(segs):
                nj = (j + 1) % segs
                sub.faces.new([rings[i][j], rings[i + 1][j], rings[i + 1][nj], rings[i][nj]])
        sub.faces.new(list(reversed(rings[0])))
        sub.faces.new(rings[-1])
        auto_box_uv(sub)
        merge_sub(bm, sub)

    def add_torus(
        bm: bmesh.types.BMesh,
        center: tuple[float, float, float],
        major_r: float,
        minor_r: float,
        major_s: int = 28,
        minor_s: int = 10,
        rot: tuple[float, float, float] = (0.0, 0.0, 0.0),
    ) -> None:
        sub = bmesh.new()
        uv_l = sub.loops.layers.uv.verify()
        rings = []
        for i in range(major_s):
            a = (i / float(major_s)) * math.tau
            ca, sa = math.cos(a), math.sin(a)
            ring = []
            for j in range(minor_s):
                b = (j / float(minor_s)) * math.tau
                r = major_r + minor_r * math.cos(b)
                z = minor_r * math.sin(b)
                ring.append(sub.verts.new(Vector((r * ca, r * sa, z))))
            rings.append(ring)
        for i in range(major_s):
            ni = (i + 1) % major_s
            for j in range(minor_s):
                nj = (j + 1) % minor_s
                f = sub.faces.new([rings[i][j], rings[ni][j], rings[ni][nj], rings[i][nj]])
                for loop, uv in zip(f.loops, [(i / major_s, j / minor_s), ((i + 1) / major_s, j / minor_s), ((i + 1) / major_s, (j + 1) / minor_s), (i / major_s, (j + 1) / minor_s)]):
                    loop[uv_l].uv = uv
        bmesh.ops.transform(sub, matrix=Matrix.Translation(Vector(center)) @ Euler(rot, "XYZ").to_matrix().to_4x4(), verts=sub.verts)
        merge_sub(bm, sub)

    def add_open_cyl_band(bm: bmesh.types.BMesh, center: tuple[float, float, float], radius: float, height: float, segs: int = 32) -> None:
        sub = bmesh.new()
        uv_l = sub.loops.layers.uv.verify()
        z0, z1 = center[2] - height * 0.5, center[2] + height * 0.5
        bot, top = [], []
        for i in range(segs + 1):
            a = (i / float(segs)) * math.tau
            x, y = center[0] + radius * math.cos(a), center[1] + radius * math.sin(a)
            bot.append(sub.verts.new(Vector((x, y, z0))))
            top.append(sub.verts.new(Vector((x, y, z1))))
        for i in range(segs):
            f = sub.faces.new([bot[i], bot[i + 1], top[i + 1], top[i]])
            u0, u1 = i / float(segs), (i + 1) / float(segs)
            for loop, uv in zip(f.loops, [(u0, 0.0), (u1, 0.0), (u1, 1.0), (u0, 1.0)]):
                loop[uv_l].uv = uv
        merge_sub(bm, sub, recalc=False)

    def add_quad(
        bm: bmesh.types.BMesh,
        center: tuple[float, float, float],
        width: float,
        height: float,
        rot: tuple[float, float, float] = (0.0, 0.0, 0.0),
    ) -> None:
        hw, hh = width * 0.5, height * 0.5
        m = Matrix.Translation(Vector(center)) @ Euler(rot, "XYZ").to_matrix().to_4x4()
        pts = [Vector((-hw, 0.0, -hh)), Vector((hw, 0.0, -hh)), Vector((hw, 0.0, hh)), Vector((-hw, 0.0, hh))]
        uv_l = bm.loops.layers.uv.verify()
        f = bm.faces.new([bm.verts.new(m @ p) for p in pts])
        for loop, uv in zip(f.loops, [(0.0, 0.0), (1.0, 0.0), (1.0, 1.0), (0.0, 1.0)]):
            loop[uv_l].uv = uv

    def add_lofted_profile(
        bm: bmesh.types.BMesh,
        sections: list[tuple[float, list[tuple[float, float]]]],
        cap_ends: bool = True,
    ) -> None:
        """Lofts a sleek multi-station hull along +Y (`sections` = list of `(y, [(x, z), ...])`)."""
        sub = bmesh.new()
        rings = []
        for y_pos, pts_xz in sections:
            rings.append([sub.verts.new(Vector((x, y_pos, z))) for (x, z) in pts_xz])
        n_p = len(rings[0])
        for i in range(len(rings) - 1):
            for j in range(n_p):
                nj = (j + 1) % n_p
                sub.faces.new([rings[i][j], rings[i][nj], rings[i + 1][nj], rings[i + 1][j]])
        if cap_ends:
            sub.faces.new(list(reversed(rings[0])))
            sub.faces.new(rings[-1])
        bmesh.ops.recalc_face_normals(sub, faces=sub.faces)
        auto_box_uv(sub, scale=0.45)
        merge_sub(bm, sub)

    # -----------------------------------------------------------------------
    # MODEL 1: pr_nar_neon_marquee.glb — Ornate Cantilevered Aurebesh Holo-Marquee
    # -----------------------------------------------------------------------
    def build_neon_marquee(tmp_dir: Path) -> tuple[list[bpy.types.Object], dict[str, dict]]:
        mats = get_mats(tmp_dir, ["dark_alloy", "durasteel", "brass", "copper", "em_gold", "em_teal", "marquee_face"])
        bm_d, bm_s, bm_b, bm_c, bm_g, bm_t, bm_f = (bmesh.new() for _ in range(7))

        # Recessed core backing chassis (3.40 x 0.56 x 1.44 m)
        add_box(bm_d, (0.0, 0.0, 0.72), (3.08, 0.24, 1.18), bevel=0.022)
        # Sculpted stepped top & bottom cantilevered armored emitter hoods
        add_tapered_box(bm_s, (0.0, 0.0, 1.35), (3.38, 0.46), (3.16, 0.34), 0.16, bevel=0.02)
        add_tapered_box(bm_s, (0.0, 0.0, 0.09), (3.16, 0.34), (3.38, 0.46), 0.16, bevel=0.02)
        # Fluted armored side end-pillars with brass corner latches
        for sx in (-1.62, 1.62):
            add_box(bm_s, (sx, 0.0, 0.72), (0.18, 0.42, 1.38), bevel=0.022)
            add_box(bm_d, (sx * 1.03, 0.0, 0.72), (0.08, 0.48, 0.92), bevel=0.014)
            for bz in (0.28, 0.72, 1.16):
                add_box(bm_b, (sx, 0.0, bz), (0.21, 0.36, 0.07), bevel=0.008)
        # Rear cantilevered mounting struts & power conduit manifold
        for sx in (-1.12, 1.12):
            add_box(bm_d, (sx, 0.24, 0.72), (0.14, 0.22, 0.96), bevel=0.015)
            add_tube(bm_c, (sx, 0.22, 1.24), (sx, 0.32, 0.20), 0.026, segs=10)
            add_box(bm_b, (sx, 0.28, 0.72), (0.18, 0.10, 0.18), bevel=0.01)
        # Focused holographic emitter lens pods along top & bottom hood lips (front & back)
        for ys in (-0.175, 0.175):
            for ex in (-1.05, -0.35, 0.35, 1.05):
                add_cyl(bm_b, (ex, ys, 1.26), 0.042, 0.032, 0.06, segs=12)
                add_cyl(bm_t, (ex, ys, 1.225), 0.028, 0.028, 0.02, segs=12)
                add_cyl(bm_b, (ex, ys, 0.18), 0.038, 0.042, 0.06, segs=12)
            # Crisp thin Hutt-gold & holo-teal trim bars tucked under hood lip
            add_box(bm_g, (0.0, ys * 1.04, 1.28), (2.94, 0.026, 0.028), bevel=0.004)
            add_box(bm_t, (0.0, ys * 1.04, 0.16), (2.94, 0.026, 0.024), bevel=0.004)
        # Double-sided animated canon Aurebesh holographic display faces
        add_quad(bm_f, (0.0, -0.132, 0.72), 2.90, 0.98, rot=(0.0, 0.0, 0.0))
        add_quad(bm_f, (0.0, 0.132, 0.72), 2.90, 0.98, rot=(0.0, 0.0, math.pi))

        objs = [o for o in [
            make_obj("mrq_dark", bm_d, mats["dark_alloy"]),
            make_obj("mrq_steel", bm_s, mats["durasteel"]),
            make_obj("mrq_brass", bm_b, mats["brass"]),
            make_obj("mrq_copper", bm_c, mats["copper"], smooth=True),
            make_obj("mrq_gold", bm_g, mats["em_gold"]),
            make_obj("mrq_teal", bm_t, mats["em_teal"], smooth=True),
            make_obj("mrq_face", bm_f, mats["marquee_face"]),
        ] if o is not None]
        mat_extras = {
            "pr_nar_mat_marquee_face": {"uv_scroll": [0.0, 0.0], "pulse_hz": 0.52, "emissive_boost": 1.30},
            "pr_nar_mat_em_gold": {"uv_scroll": [0.0, 0.0], "pulse_hz": 0.35, "emissive_boost": 1.15},
            "pr_nar_mat_em_teal": {"uv_scroll": [0.0, 0.0], "pulse_hz": 0.45, "emissive_boost": 1.15},
        }
        return objs, mat_extras

    # -----------------------------------------------------------------------
    # MODEL 2: pr_nar_neon_pillar.glb — Architectural SWTOR Holo-Pylon
    # -----------------------------------------------------------------------
    def build_neon_pillar(tmp_dir: Path) -> tuple[list[bpy.types.Object], dict[str, dict]]:
        mats = get_mats(tmp_dir, ["dark_alloy", "durasteel", "brass", "em_gold", "em_teal", "pillar_holo"])
        bm_d, bm_s, bm_b, bm_g, bm_t, bm_h = (bmesh.new() for _ in range(6))

        # Multi-tier brutalist octagonal anchor plinth (min_z = 0.0)
        add_cyl(bm_d, (0.0, 0.0, 0.10), 0.38, 0.34, 0.20, segs=8)
        add_cyl(bm_s, (0.0, 0.0, 0.28), 0.32, 0.26, 0.18, segs=8)
        add_torus(bm_b, (0.0, 0.0, 0.36), 0.265, 0.022, major_s=24, minor_s=8)
        # 4 heavy angled corner anchor buttress fins at base
        for k in range(4):
            a = k * math.pi * 0.5 + math.pi * 0.25
            add_box(bm_d, (math.cos(a) * 0.24, math.sin(a) * 0.24, 0.44), (0.10, 0.22, 0.68), bevel=0.015, rot=(0.0, 0.0, a))
        # Tapered fluted durasteel architectural column (Z = 0.36..3.32)
        add_tapered_box(bm_s, (0.0, 0.0, 1.84), (0.36, 0.36), (0.28, 0.28), 2.96, bevel=0.024)
        # Recessed dark vertical spine armor ribs & brass belt collars
        for k in range(4):
            a = k * math.pi * 0.5
            rx, ry = math.cos(a) * 0.17, math.sin(a) * 0.17
            add_box(bm_d, (rx, ry, 1.84), (0.06, 0.12, 2.74), bevel=0.008, rot=(0.0, 0.0, a))
        for rz, rw in [(0.92, 0.40), (1.84, 0.37), (2.78, 0.34)]:
            add_box(bm_b, (0.0, 0.0, rz), (rw, rw, 0.065), bevel=0.01)
            add_box(bm_g, (0.0, 0.0, rz), (rw + 0.014, rw + 0.014, 0.022), bevel=0.004)
        # Vertical recessed architectural light slits along diagonal chamfer faces
        for k in range(4):
            a = k * math.pi * 0.5 + math.pi * 0.25
            add_box(bm_t, (math.cos(a) * 0.195, math.sin(a) * 0.195, 1.84), (0.028, 0.028, 2.52), bevel=0.004, rot=(0.0, 0.0, a))
        # Dual cantilevered side emitter arms & projecting vertical Aurebesh holo-fin blades!
        for sx_s in (-1.0, 1.0):
            for az in (0.98, 2.74):
                add_box(bm_d, (sx_s * 0.26, 0.0, az), (0.22, 0.09, 0.09), bevel=0.01)
                add_cyl(bm_b, (sx_s * 0.36, 0.0, az), 0.036, 0.036, 0.12, segs=12)
            # Single double-sided translucent vertical Aurebesh holographic fin blade (zero double-exposure!)
            add_quad(bm_h, (sx_s * 0.36, 0.0, 1.86), 0.26, 1.66, rot=(0.0, 0.0, 0.0))
        # Ornate louvered lantern crown & top finial beacon (Z = 3.32..3.85)
        add_tapered_box(bm_d, (0.0, 0.0, 3.44), (0.40, 0.40), (0.48, 0.48), 0.22, bevel=0.02)
        add_cyl(bm_g, (0.0, 0.0, 3.60), 0.16, 0.14, 0.16, segs=12)
        for k in range(4):
            a = k * math.pi * 0.5
            add_box(bm_s, (math.cos(a) * 0.18, math.sin(a) * 0.18, 3.60), (0.04, 0.08, 0.22), bevel=0.006, rot=(0.0, 0.0, a))
        add_tapered_box(bm_s, (0.0, 0.0, 3.76), (0.46, 0.46), (0.22, 0.22), 0.14, bevel=0.015)
        add_cyl(bm_b, (0.0, 0.0, 3.84), 0.06, 0.03, 0.08, segs=12)

        objs = [o for o in [
            make_obj("pil_dark", bm_d, mats["dark_alloy"]),
            make_obj("pil_steel", bm_s, mats["durasteel"]),
            make_obj("pil_brass", bm_b, mats["brass"], smooth=True),
            make_obj("pil_gold", bm_g, mats["em_gold"], smooth=True),
            make_obj("pil_teal", bm_t, mats["em_teal"]),
            make_obj("pil_holo", bm_h, mats["pillar_holo"]),
        ] if o is not None]
        mat_extras = {
            "pr_nar_mat_pillar_holo": {"uv_scroll": [0.0, -0.06], "pulse_hz": 0.62, "emissive_boost": 1.32},
            "pr_nar_mat_em_gold": {"uv_scroll": [0.0, 0.0], "pulse_hz": 0.42, "emissive_boost": 1.18},
            "pr_nar_mat_em_teal": {"uv_scroll": [0.0, 0.0], "pulse_hz": 0.55, "emissive_boost": 1.15},
        }
        return objs, mat_extras

    # -----------------------------------------------------------------------
    # MODEL 3: pr_nar_shanty_awning.glb — Reclaimed Urban Sprawl Shelter Canopy
    # -----------------------------------------------------------------------
    def build_shanty_awning(tmp_dir: Path) -> tuple[list[bpy.types.Object], dict[str, dict]]:
        mats = get_mats(tmp_dir, ["dark_alloy", "durasteel", "corrugated", "canvas_tarp", "industrial", "copper", "em_amber"])
        bm_d, bm_s, bm_cor, bm_tarp, bm_ind, bm_c, bm_lamp = (bmesh.new() for _ in range(7))

        # Heavy bolted salvage girder posts (rear tall Z=2.70, front Z=2.20) + gusset plates
        for sx in (-1.74, 1.74):
            add_box(bm_d, (sx, 0.88, 0.05), (0.26, 0.26, 0.10), bevel=0.012)
            add_box(bm_d, (sx, -0.84, 0.05), (0.24, 0.24, 0.10), bevel=0.012)
            # Rear I-beam post & front pipe stanchion
            add_box(bm_d, (sx, 0.88, 1.38), (0.11, 0.12, 2.66), bevel=0.01)
            add_box(bm_s, (sx, 0.88, 1.38), (0.14, 0.04, 2.60), bevel=0.006)
            add_cyl(bm_d, (sx, -0.84, 1.14), 0.052, 0.048, 2.18, segs=12)
            # Welded diagonal wind braces & roof rafters
            add_tube(bm_s, (sx, 0.88, 2.68), (sx, -0.96, 2.16), 0.036, segs=10)
            add_tube(bm_d, (sx, 0.88, 1.72), (sx, 0.05, 2.42), 0.026, segs=8)
            add_tube(bm_d, (sx, -0.84, 1.56), (sx, -0.18, 2.34), 0.024, segs=8)
        # Center roof rafter & horizontal purlins
        add_tube(bm_s, (0.0, 0.88, 2.70), (0.0, -0.96, 2.18), 0.032, segs=10)
        for py_r, pz_r in [(0.88, 2.66), (0.0, 2.42), (-0.86, 2.18)]:
            add_box(bm_d, (0.0, py_r, pz_r), (3.64, 0.08, 0.08), bevel=0.01)

        # Patched corrugated sheet-metal roof (left 58% + right rear patch, staggered for reclaimed grit!)
        def add_corrugated_sheet(bm_t: bmesh.types.BMesh, x0: float, x1: float, y_back: float, y_front: float, z_back: float, z_front: float, z_lift: float = 0.0) -> None:
            sub = bmesh.new()
            uv_l = sub.loops.layers.uv.verify()
            nx, ny = 18, 6
            grid = []
            for iy in range(ny + 1):
                fv = iy / float(ny)
                y = y_back * (1.0 - fv) + y_front * fv
                zb = z_back * (1.0 - fv) + z_front * fv + z_lift
                row = []
                for ix in range(nx + 1):
                    fu = ix / float(nx)
                    x = x0 * (1.0 - fu) + x1 * fu
                    wave = 0.028 * math.sin(fu * math.tau * 7.0)
                    row.append(sub.verts.new(Vector((x, y, zb + wave))))
                grid.append(row)
            for iy in range(ny):
                for ix in range(nx):
                    f = sub.faces.new([grid[iy][ix], grid[iy][ix + 1], grid[iy + 1][ix + 1], grid[iy + 1][ix]])
                    for loop, uv in zip(f.loops, [(ix / nx, iy / ny), ((ix + 1) / nx, iy / ny), ((ix + 1) / nx, (iy + 1) / ny), (ix / nx, (iy + 1) / ny)]):
                        loop[uv_l].uv = uv
            merge_sub(bm_t, sub, recalc=False)

        add_corrugated_sheet(bm_cor, -1.86, 0.36, 0.96, -1.02, 2.74, 2.20, 0.02)
        add_corrugated_sheet(bm_cor, 0.16, 1.88, 0.96, -0.25, 2.76, 2.40, 0.05)

        # Draped weathered oiled canvas tarp overlapping right & front-eave valence
        sub_t = bmesh.new()
        uv_l = sub_t.loops.layers.uv.verify()
        nx, ny = 14, 8
        grid = []
        for iy in range(ny + 1):
            fv = iy / float(ny)
            y = 0.55 * (1.0 - fv) + (-1.04) * fv
            zb = 2.66 * (1.0 - fv) + 2.18 * fv
            row = []
            for ix in range(nx + 1):
                fu = ix / float(nx)
                x = -0.35 + fu * 2.22
                sag = 0.08 * math.sin(fv * math.pi) * (0.55 + 0.45 * math.sin(fu * math.pi * 2.0))
                row.append(sub_t.verts.new(Vector((x, y, zb - sag + 0.03))))
            grid.append(row)
        for iy in range(ny):
            for ix in range(nx):
                f = sub_t.faces.new([grid[iy][ix], grid[iy][ix + 1], grid[iy + 1][ix + 1], grid[iy + 1][ix]])
                for loop, uv in zip(f.loops, [(ix / nx, iy / ny), ((ix + 1) / nx, iy / ny), ((ix + 1) / nx, (iy + 1) / ny), (ix / nx, (iy + 1) / ny)]):
                    loop[uv_l].uv = uv
        merge_sub(bm_tarp, sub_t, recalc=False)

        # Twin dangling caged industrial sodium-amber worklamps under front eave
        for lx in (-0.86, 0.86):
            add_tube(bm_d, (lx, -0.72, 2.22), (lx, -0.72, 1.94), 0.014, segs=8)
            add_cyl(bm_s, (lx, -0.72, 1.92), 0.18, 0.07, 0.10, segs=14)
            add_cyl(bm_lamp, (lx, -0.72, 1.84), 0.075, 0.06, 0.10, segs=12)
            # Protective wire cage rings around bulb
            add_torus(bm_d, (lx, -0.72, 1.82), 0.095, 0.008, major_s=14, minor_s=6)
        # Sagging jury-rigged insulated power cables across rear & side struts + junction box
        add_catenary_cable(bm_c, (-1.72, 0.84, 2.48), (1.72, 0.84, 2.48), sag=0.28, radius=0.022)
        add_catenary_cable(bm_d, (-1.70, 0.82, 2.38), (1.70, 0.82, 2.38), sag=0.36, radius=0.016)
        add_catenary_cable(bm_d, (-1.72, 0.80, 2.36), (-0.86, -0.72, 2.10), sag=0.14, radius=0.014)
        add_box(bm_s, (-1.74, 0.72, 1.44), (0.22, 0.18, 0.34), bevel=0.015)
        add_box(bm_lamp, (-1.74, 0.625, 1.54), (0.06, 0.02, 0.03), bevel=0.004)
        # Reclaimed cargo crate & pressurized fuel cylinder tucked neatly beside rear-right post
        add_box(bm_ind, (1.28, 0.56, 0.30), (0.64, 0.52, 0.60), bevel=0.02)
        add_cyl(bm_c, (0.76, 0.60, 0.42), 0.16, 0.16, 0.84, segs=14)
        add_torus(bm_d, (0.76, 0.60, 0.64), 0.168, 0.014, major_s=16, minor_s=6)
        add_torus(bm_d, (0.76, 0.60, 0.22), 0.168, 0.014, major_s=16, minor_s=6)

        objs = [o for o in [
            make_obj("shanty_dark", bm_d, mats["dark_alloy"]),
            make_obj("shanty_steel", bm_s, mats["durasteel"]),
            make_obj("shanty_corr", bm_cor, mats["corrugated"], smooth=True),
            make_obj("shanty_tarp", bm_tarp, mats["canvas_tarp"], smooth=True),
            make_obj("shanty_crate", bm_ind, mats["industrial"]),
            make_obj("shanty_cable", bm_c, mats["copper"], smooth=True),
            make_obj("shanty_lamp", bm_lamp, mats["em_amber"], smooth=True),
        ] if o is not None]
        mat_extras = {
            "pr_nar_mat_em_amber": {"uv_scroll": [0.0, 0.0], "pulse_hz": 1.65, "emissive_boost": 1.25},
        }
        return objs, mat_extras

    # -----------------------------------------------------------------------
    # MODEL 4: pr_nar_bounty_kiosk.glb — SWTOR Armored Bounty / HoloNet Terminal
    # -----------------------------------------------------------------------
    def build_bounty_kiosk(tmp_dir: Path) -> tuple[list[bpy.types.Object], dict[str, dict]]:
        mats = get_mats(tmp_dir, ["dark_alloy", "durasteel", "brass", "em_gold", "em_teal", "bounty_screen", "bounty_holo_ring"])
        bm_d, bm_s, bm_b, bm_g, bm_t, bm_scr, bm_holo = (bmesh.new() for _ in range(7))

        # Heavy stepped octagonal anchor base + Hutt-brass collar (min_z = 0.0)
        add_cyl(bm_d, (0.0, 0.0, 0.09), 0.62, 0.56, 0.18, segs=8)
        add_cyl(bm_s, (0.0, 0.0, 0.24), 0.50, 0.46, 0.14, segs=8)
        add_torus(bm_b, (0.0, 0.0, 0.20), 0.53, 0.018, major_s=24, minor_s=8)
        # Main armored terminal core column & rear heatsink ribs
        add_tapered_box(bm_d, (0.0, 0.08, 0.96), (0.68, 0.48), (0.60, 0.42), 1.34, bevel=0.025)
        for rz in (0.55, 0.72, 0.89, 1.06, 1.23):
            add_box(bm_s, (0.0, 0.30, rz), (0.48, 0.08, 0.06), bevel=0.008)
        # Sculpted flanking side privacy cowls / armored wings
        for sx in (-0.39, 0.39):
            add_box(bm_s, (sx, -0.02, 1.08), (0.11, 0.62, 1.48), bevel=0.02)
            add_box(bm_b, (sx * 1.04, -0.18, 1.18), (0.05, 0.14, 0.88), bevel=0.008)
            add_box(bm_g, (sx, -0.335, 1.18), (0.032, 0.022, 0.96), bevel=0.004)
        # Protective overhead Star Wars terminal visor hood shielding screen from glare
        add_tapered_box(bm_s, (0.0, -0.06, 1.72), (0.86, 0.74), (0.72, 0.54), 0.18, bevel=0.02)
        add_box(bm_d, (0.0, -0.34, 1.62), (0.76, 0.26, 0.07), bevel=0.01, rot=(0.24, 0.0, 0.0))
        # Recessed angled primary Bounty Screen facing -Y/+Z cleanly
        add_box(bm_d, (0.0, -0.17, 1.32), (0.68, 0.12, 0.46), bevel=0.014, rot=(-0.20, 0.0, 0.0))
        add_quad(bm_scr, (0.0, -0.238, 1.33), 0.60, 0.38, rot=(-0.20, 0.0, 0.0))
        # Protruding angled keyboard & cred-chip reader deck below screen
        add_box(bm_s, (0.0, -0.30, 0.95), (0.70, 0.30, 0.09), bevel=0.015, rot=(-0.48, 0.0, 0.0))
        for kx in (-0.22, -0.08, 0.06, 0.20):
            add_box(bm_t if kx < 0.15 else bm_g, (kx, -0.34, 1.00), (0.10, 0.07, 0.022), bevel=0.004, rot=(-0.48, 0.0, 0.0))
        # Upper holographic projector hub + dual armored emitter masts + rotating Aurebesh holo-band
        add_cyl(bm_d, (0.0, 0.02, 1.88), 0.34, 0.28, 0.18, segs=12)
        add_cyl(bm_b, (0.0, 0.02, 1.99), 0.26, 0.22, 0.06, segs=16)
        add_cyl(bm_t, (0.0, 0.02, 2.02), 0.15, 0.15, 0.025, segs=16)
        for sx in (-0.49, 0.49):
            add_tube(bm_s, (sx * 0.56, 0.02, 1.95), (sx, 0.02, 2.12), 0.026, segs=10)
            add_tube(bm_s, (sx, 0.02, 2.12), (sx, 0.02, 2.60), 0.022, segs=10)
            add_cyl(bm_b, (sx, 0.02, 2.62), 0.036, 0.026, 0.06, segs=10)
        add_open_cyl_band(bm_holo, (0.0, 0.02, 2.36), 0.47, 0.46, segs=32)
        add_torus(bm_g, (0.0, 0.02, 2.12), 0.48, 0.015, major_s=32, minor_s=8)
        add_torus(bm_t, (0.0, 0.02, 2.60), 0.48, 0.015, major_s=32, minor_s=8)

        objs = [o for o in [
            make_obj("bty_dark", bm_d, mats["dark_alloy"]),
            make_obj("bty_steel", bm_s, mats["durasteel"]),
            make_obj("bty_brass", bm_b, mats["brass"], smooth=True),
            make_obj("bty_gold", bm_g, mats["em_gold"], smooth=True),
            make_obj("bty_teal", bm_t, mats["em_teal"], smooth=True),
            make_obj("bty_scr", bm_scr, mats["bounty_screen"]),
            make_obj("bty_holo", bm_holo, mats["bounty_holo_ring"], smooth=True),
        ] if o is not None]
        mat_extras = {
            "pr_nar_mat_bounty_holo_ring": {"uv_scroll": [0.14, 0.0], "pulse_hz": 0.65, "emissive_boost": 1.35},
            "pr_nar_mat_bounty_screen": {"uv_scroll": [0.0, 0.0], "pulse_hz": 0.35, "emissive_boost": 1.20},
            "pr_nar_mat_em_gold": {"uv_scroll": [0.0, 0.0], "pulse_hz": 0.40, "emissive_boost": 1.15},
            "pr_nar_mat_em_teal": {"uv_scroll": [0.0, 0.0], "pulse_hz": 0.50, "emissive_boost": 1.15},
        }
        return objs, mat_extras

    # -----------------------------------------------------------------------
    # MODEL 5: pr_nar_vent_stack.glb — Reclaimed Industrial Exhaust Scrubber Stack
    # -----------------------------------------------------------------------
    def build_vent_stack(tmp_dir: Path) -> tuple[list[bpy.types.Object], dict[str, dict]]:
        mats = get_mats(tmp_dir, ["dark_alloy", "durasteel", "industrial", "copper", "gauge_dial", "em_emerald", "em_amber"])
        bm_d, bm_s, bm_ind, bm_c, bm_gd, bm_em, bm_amb = (bmesh.new() for _ in range(7))

        # Bolted industrial flange base & beveled scrubber body (min_z = 0.0)
        add_box(bm_d, (0.0, 0.0, 0.09), (1.16, 0.96, 0.18), bevel=0.02)
        add_box(bm_ind, (0.0, 0.0, 0.92), (0.98, 0.80, 1.50), bevel=0.03)
        # Reinforced vertical corner armor gussets
        for sx in (-0.48, 0.48):
            for sy in (-0.39, 0.39):
                add_box(bm_d, (sx, sy, 0.92), (0.10, 0.10, 1.54), bevel=0.012)
        # Upper sloped collector manifold cap
        add_tapered_box(bm_s, (0.0, 0.0, 1.78), (1.02, 0.84), (0.82, 0.66), 0.24, bevel=0.02)
        # Twin unequal-height flanged exhaust stacks with baffled rain-hood caps (NO glowing green balls!)
        for px, top_h in [(-0.24, 2.62), (0.24, 2.34)]:
            pipe_h = top_h - 1.84
            mid_z = 1.84 + pipe_h * 0.5
            add_cyl(bm_s, (px, 0.04, mid_z), 0.155, 0.145, pipe_h, segs=18)
            # Bolted collar rings along stack
            for cz in (1.92, mid_z, top_h - 0.10):
                add_torus(bm_d, (px, 0.04, cz), 0.165, 0.020, major_s=18, minor_s=8)
            # Baffled louver exhaust hood on top
            add_cyl(bm_d, (px, 0.04, top_h + 0.03), 0.20, 0.17, 0.08, segs=18)
            add_cyl(bm_em, (px, 0.04, top_h - 0.04), 0.11, 0.11, 0.06, segs=16)
        # Recessed front & rear louvered intake grilles with angled internal turbine fan blades!
        for yd in (-1.0, 1.0):
            add_box(bm_d, (0.0, yd * 0.39, 0.94), (0.72, 0.08, 0.86), bevel=0.015)
            # Internal turbine hub + 6 angled fan blades + soft recessed toxic/heat core glow behind blades
            add_cyl(bm_em, (0.0, yd * 0.37, 0.94), 0.26, 0.26, 0.03, segs=18, rot=(math.pi * 0.5, 0.0, 0.0))
            add_cyl(bm_s, (0.0, yd * 0.39, 0.94), 0.09, 0.09, 0.06, segs=12, rot=(math.pi * 0.5, 0.0, 0.0))
            for k in range(6):
                a = k * (math.tau / 6.0)
                bx = math.cos(a) * 0.17
                bz = 0.94 + math.sin(a) * 0.17
                add_box(bm_s, (bx, yd * 0.395, bz), (0.20, 0.025, 0.06), bevel=0.003, rot=(0.35, a, 0.0))
            # Outer protective slatted grille bars over fan
            for lz in (0.62, 0.75, 0.88, 1.01, 1.14, 1.27):
                add_box(bm_d, (0.0, yd * 0.425, lz), (0.66, 0.045, 0.030), bevel=0.004, rot=(yd * 0.28, 0.0, 0.0))
            # Amber hazard status bar above grille
            add_box(bm_amb, (0.0, yd * 0.41, 1.48), (0.62, 0.032, 0.045), bevel=0.005)
        # Side copper pressure-relief elbow manifold + valve handwheel + analog pressure gauge dial!
        add_tube(bm_c, (-0.50, 0.14, 0.42), (-0.60, 0.14, 0.42), 0.055, segs=12)
        add_tube(bm_c, (-0.58, 0.14, 0.42), (-0.58, 0.14, 1.56), 0.052, segs=12)
        add_tube(bm_c, (-0.58, 0.14, 1.56), (-0.42, 0.14, 1.56), 0.055, segs=12)
        # Valve wheel on side pipe
        add_torus(bm_d, (-0.64, 0.14, 0.98), 0.11, 0.016, major_s=16, minor_s=8, rot=(0.0, math.pi * 0.5, 0.0))
        add_tube(bm_d, (-0.64, 0.03, 0.98), (-0.64, 0.25, 0.98), 0.012, segs=8)
        add_tube(bm_d, (-0.64, 0.14, 0.87), (-0.64, 0.14, 1.09), 0.012, segs=8)
        # Analog pressure gauge mounted on +X side
        add_cyl(bm_s, (0.52, -0.14, 1.24), 0.11, 0.11, 0.08, segs=16, rot=(0.0, math.pi * 0.5, 0.0))
        add_quad(bm_gd, (0.562, -0.14, 1.24), 0.18, 0.18, rot=(0.0, 0.0, math.pi * 0.5))

        objs = [o for o in [
            make_obj("vnt_dark", bm_d, mats["dark_alloy"]),
            make_obj("vnt_steel", bm_s, mats["durasteel"], smooth=True),
            make_obj("vnt_ind", bm_ind, mats["industrial"]),
            make_obj("vnt_pipe", bm_c, mats["copper"], smooth=True),
            make_obj("vnt_gauge", bm_gd, mats["gauge_dial"]),
            make_obj("vnt_em", bm_em, mats["em_emerald"], smooth=True),
            make_obj("vnt_amb", bm_amb, mats["em_amber"]),
        ] if o is not None]
        mat_extras = {
            "pr_nar_mat_em_emerald": {"uv_scroll": [0.0, 0.0], "pulse_hz": 0.90, "emissive_boost": 1.15},
            "pr_nar_mat_em_amber": {"uv_scroll": [0.0, 0.0], "pulse_hz": 1.25, "emissive_boost": 1.20},
        }
        return objs, mat_extras

    # -----------------------------------------------------------------------
    # MODEL 6: pr_nar_speeder.glb — Sleek Sculpted 3951 BBY Star Wars Airspeeder
    # -----------------------------------------------------------------------
    def build_speeder(tmp_dir: Path) -> tuple[list[bpy.types.Object], dict[str, dict]]:
        mats = get_mats(tmp_dir, ["speeder_hull", "dark_alloy", "durasteel", "canopy_glass", "em_headlight", "em_crimson", "em_amber"])
        bm_hull, bm_d, bm_s, bm_gl, bm_hl, bm_cr, bm_amb = (bmesh.new() for _ in range(7))

        # Smoothly lofted aerodynamic central fuselage (nose +Y = +2.45m, tail -Y = -2.35m)
        hull_stations = [
            (-2.25, [(-0.48, 0.24), (0.48, 0.24), (0.58, 0.46), (0.36, 0.64), (-0.36, 0.64), (-0.58, 0.46)]),
            (-1.20, [(-0.62, 0.20), (0.62, 0.20), (0.76, 0.48), (0.46, 0.72), (-0.46, 0.72), (-0.76, 0.48)]),
            (0.10,  [(-0.64, 0.18), (0.64, 0.18), (0.78, 0.46), (0.48, 0.70), (-0.48, 0.70), (-0.78, 0.46)]),
            (1.35,  [(-0.46, 0.20), (0.46, 0.20), (0.58, 0.42), (0.34, 0.56), (-0.34, 0.56), (-0.58, 0.42)]),
            (2.25,  [(-0.26, 0.24), (0.26, 0.24), (0.34, 0.36), (0.20, 0.44), (-0.20, 0.44), (-0.34, 0.36)]),
            (2.48,  [(-0.16, 0.27), (0.16, 0.27), (0.20, 0.34), (0.12, 0.38), (-0.12, 0.38), (-0.20, 0.34)]),
        ]
        add_lofted_profile(bm_hull, hull_stations)

        # Curved tinted transparisteel cockpit canopy bubble (smooth loft!)
        canopy_stations = [
            (-0.78, [(-0.34, 0.68), (0.34, 0.68), (0.26, 0.88), (0.0, 0.94), (-0.26, 0.88)]),
            (-0.15, [(-0.42, 0.66), (0.42, 0.66), (0.32, 0.98), (0.0, 1.05), (-0.32, 0.98)]),
            (0.68,  [(-0.38, 0.62), (0.38, 0.62), (0.26, 0.90), (0.0, 0.96), (-0.26, 0.90)]),
            (1.22,  [(-0.28, 0.54), (0.28, 0.54), (0.18, 0.64), (0.0, 0.66), (-0.18, 0.64)]),
        ]
        add_lofted_profile(bm_gl, canopy_stations)
        # Metallic cockpit roll-bar arch & dorsal spine louver deck
        add_torus(bm_s, (0.0, -0.30, 0.72), 0.36, 0.032, major_s=18, minor_s=8, rot=(math.pi * 0.5, 0.0, 0.0))
        for vy in (-1.05, -1.32, -1.59, -1.86):
            add_box(bm_d, (0.0, vy, 0.68), (0.58, 0.14, 0.06), bevel=0.01)

        # Swept outboard aerodynamic pontoon fenders, twin turbine nacelles & crimson rear exhausts
        for sx in (-1.0, 1.0):
            # Sculpted side pontoon wing-pod loft
            pod_stations = [
                (-2.05, [(sx * 0.82, 0.24), (sx * 1.32, 0.28), (sx * 1.42, 0.44), (sx * 0.94, 0.56)]),
                (-0.65, [(sx * 0.76, 0.22), (sx * 1.38, 0.26), (sx * 1.48, 0.42), (sx * 0.88, 0.54)]),
                (0.95,  [(sx * 0.66, 0.24), (sx * 1.18, 0.28), (sx * 1.24, 0.40), (sx * 0.74, 0.48)]),
                (1.75,  [(sx * 0.52, 0.28), (sx * 0.84, 0.30), (sx * 0.88, 0.38), (sx * 0.58, 0.42)]),
            ]
            # Keep counter-clockwise winding consistent for both sides
            if sx < 0:
                pod_stations = [(y, list(reversed(pts))) for (y, pts) in pod_stations]
            add_lofted_profile(bm_s, pod_stations)
            # Wing-strake connecting fuselage to pontoon
            add_box(bm_d, (sx * 0.78, -0.35, 0.36), (0.46, 2.35, 0.14), bevel=0.02)
            # Sculpted outboard cylindrical turbine engine pod + flared thruster bell
            add_cyl(bm_d, (sx * 1.08, -1.55, 0.42), 0.24, 0.28, 1.48, segs=18, rot=(math.pi * 0.5, 0.0, 0.0))
            add_cyl(bm_s, (sx * 1.08, -2.32, 0.42), 0.21, 0.26, 0.26, segs=18, rot=(math.pi * 0.5, 0.0, 0.0))
            # Glowing crimson-red repulsor exhaust core (matches realistic traffic ribbons!)
            add_cyl(bm_cr, (sx * 1.08, -2.42, 0.42), 0.18, 0.16, 0.10, segs=16, rot=(math.pi * 0.5, 0.0, 0.0))
            # Swept rear dorsal stabilizer fin
            add_tapered_box(bm_hull, (sx * 1.26, -1.68, 0.68), (0.08, 0.86), (0.05, 0.42), 0.44, rot=(0.0, sx * 0.26, 0.0), bevel=0.01)
            # Forward warm white-gold recessed headlights on prow & side amber nav markers
            add_box(bm_hl, (sx * 0.70, 1.76, 0.35), (0.24, 0.08, 0.09), bevel=0.01)
            add_box(bm_amb, (sx * 1.44, -0.50, 0.36), (0.06, 0.44, 0.06), bevel=0.008)
        # Center lower prow headlight bar & nose intake grille
        add_box(bm_d, (0.0, 2.44, 0.30), (0.36, 0.08, 0.10), bevel=0.01)
        add_box(bm_hl, (0.0, 2.48, 0.35), (0.34, 0.05, 0.06), bevel=0.008)
        # Rear wide crimson brake/tail light bar
        add_box(bm_cr, (0.0, -2.28, 0.44), (0.94, 0.06, 0.08), bevel=0.01)

        objs = [o for o in [
            make_obj("spd_hull", bm_hull, mats["speeder_hull"], smooth=True),
            make_obj("spd_dark", bm_d, mats["dark_alloy"], smooth=True),
            make_obj("spd_steel", bm_s, mats["durasteel"], smooth=True),
            make_obj("spd_glass", bm_gl, mats["canopy_glass"], smooth=True),
            make_obj("spd_hl", bm_hl, mats["em_headlight"]),
            make_obj("spd_cr", bm_cr, mats["em_crimson"], smooth=True),
            make_obj("spd_amb", bm_amb, mats["em_amber"]),
        ] if o is not None]
        mat_extras = {
            "pr_nar_mat_em_crimson": {"uv_scroll": [0.0, 0.0], "pulse_hz": 0.90, "emissive_boost": 1.45},
            "pr_nar_mat_em_headlight": {"uv_scroll": [0.0, 0.0], "pulse_hz": 0.0, "emissive_boost": 1.35},
            "pr_nar_mat_em_amber": {"uv_scroll": [0.0, 0.0], "pulse_hz": 0.70, "emissive_boost": 1.10},
        }
        return objs, mat_extras

    # -----------------------------------------------------------------------
    # MODEL 7 (NEW): pr_nar_holo_billboard.glb — Towering Cantilevered Holo Billboard
    # -----------------------------------------------------------------------
    def build_holo_billboard(tmp_dir: Path) -> tuple[list[bpy.types.Object], dict[str, dict]]:
        mats = get_mats(tmp_dir, ["dark_alloy", "durasteel", "brass", "em_crimson", "em_teal", "billboard_holo"])
        bm_d, bm_s, bm_b, bm_cr, bm_t, bm_h = (bmesh.new() for _ in range(6))

        # Heavy industrial horizontal truss booms (bottom Z=0.14, top Z=2.24; width 4.80m)
        for bz in (0.14, 2.24):
            add_box(bm_d, (0.0, 0.0, bz), (4.80, 0.34, 0.16), bevel=0.018)
            add_box(bm_s, (0.0, 0.0, bz + (0.08 if bz < 1.0 else -0.08)), (4.60, 0.44, 0.06), bevel=0.01)
        # Side vertical steel truss columns with diagonal X-bracing
        for sx in (-2.30, 2.30):
            add_box(bm_s, (sx, -0.14, 1.19), (0.14, 0.12, 2.24), bevel=0.015)
            add_box(bm_s, (sx, 0.14, 1.19), (0.14, 0.12, 2.24), bevel=0.015)
            for z0, z1 in [(0.24, 1.19), (1.19, 2.14)]:
                add_tube(bm_d, (sx, -0.14, z0), (sx, 0.14, z1), 0.025, segs=8)
                add_tube(bm_d, (sx, 0.14, z0), (sx, -0.14, z1), 0.025, segs=8)
            # Aviation warning strobe beacons atop both corner towers
            add_cyl(bm_d, (sx, 0.0, 2.38), 0.06, 0.05, 0.12, segs=12)
            add_cyl(bm_cr, (sx, 0.0, 2.46), 0.045, 0.035, 0.07, segs=12)
        # Bottom maintenance catwalk rail & rear mounting cantilever struts
        add_box(bm_d, (0.0, 0.32, 0.10), (4.20, 0.32, 0.05), bevel=0.008)
        for cx in (-1.60, 0.0, 1.60):
            add_tube(bm_s, (cx, 0.46, 0.10), (cx, 0.46, 0.62), 0.018, segs=8)
        add_tube(bm_s, (-1.60, 0.46, 0.62), (1.60, 0.46, 0.62), 0.018, segs=8)
        # 4 pairs of focused brass/teal holo-projector lens pods aimed across aperture
        for px in (-1.50, -0.50, 0.50, 1.50):
            for bz, sgn in [(0.26, 1.0), (2.12, -1.0)]:
                add_cyl(bm_b, (px, 0.0, bz), 0.065, 0.048, 0.12, segs=14)
                add_cyl(bm_t, (px, 0.0, bz + sgn * 0.065), 0.042, 0.042, 0.03, segs=14)
        # Single double-sided translucent animated canon Aurebesh holographic plane (crisp, zero ghosting!)
        add_quad(bm_h, (0.0, 0.0, 1.19), 4.24, 1.78, rot=(0.0, 0.0, 0.0))

        objs = [o for o in [
            make_obj("bb_dark", bm_d, mats["dark_alloy"]),
            make_obj("bb_steel", bm_s, mats["durasteel"]),
            make_obj("bb_brass", bm_b, mats["brass"], smooth=True),
            make_obj("bb_cr", bm_cr, mats["em_crimson"], smooth=True),
            make_obj("bb_teal", bm_t, mats["em_teal"], smooth=True),
            make_obj("bb_holo", bm_h, mats["billboard_holo"]),
        ] if o is not None]
        mat_extras = {
            "pr_nar_mat_billboard_holo": {"uv_scroll": [0.0, 0.0], "pulse_hz": 0.45, "emissive_boost": 1.32},
            "pr_nar_mat_em_crimson": {"uv_scroll": [0.0, 0.0], "pulse_hz": 1.10, "emissive_boost": 1.30},
            "pr_nar_mat_em_teal": {"uv_scroll": [0.0, 0.0], "pulse_hz": 0.50, "emissive_boost": 1.18},
        }
        return objs, mat_extras

    # -----------------------------------------------------------------------
    # MODEL 8 (NEW): pr_nar_cable_arch.glb — Overhead Reclaimed Utility Gantry & Cable Span
    # -----------------------------------------------------------------------
    def build_cable_arch(tmp_dir: Path) -> tuple[list[bpy.types.Object], dict[str, dict]]:
        """
        Overhead suspended utility truss, drooping catenary power/fuel cables, caged sodium
        work-lanterns, and weathered Aurebesh sector sign plate (4.80 x 0.88 x 1.25 m).
        Mounted overhead at Z = floor + 3.25m -> zero floor obstruction in narrow corridors!
        """
        mats = get_mats(tmp_dir, ["dark_alloy", "durasteel", "copper", "industrial", "em_amber", "reclaimed_sign"])
        bm_d, bm_s, bm_c, bm_ind, bm_amb, bm_sgn = (bmesh.new() for _ in range(6))

        # Horizontal riveted overhead steel truss beam (top at Z=1.18, main span Z=0.88..1.16)
        add_box(bm_d, (0.0, 0.0, 1.12), (4.80, 0.24, 0.12), bevel=0.015)
        add_box(bm_s, (0.0, 0.0, 0.88), (4.60, 0.20, 0.09), bevel=0.012)
        # Truss zigzag diagonal web members between upper & lower chords
        xs_t = [-2.20, -1.65, -1.10, -0.55, 0.0, 0.55, 1.10, 1.65, 2.20]
        for i in range(len(xs_t) - 1):
            add_tube(bm_d, (xs_t[i], 0.0, 0.88), (xs_t[i + 1], 0.0, 1.12), 0.022, segs=8)
            add_tube(bm_d, (xs_t[i + 1], 0.0, 0.88), (xs_t[i], 0.0, 1.12), 0.022, segs=8)
        # End wall-mount anchor brackets & conduit clamps
        for sx in (-2.34, 2.34):
            add_box(bm_ind, (sx, 0.0, 0.92), (0.14, 0.52, 0.62), bevel=0.015)
            add_box(bm_s, (sx * 0.92, 0.0, 0.68), (0.34, 0.18, 0.10), bevel=0.01)
        # 4 drooping catenary insulated power & fuel cable bundles spanning underneath!
        add_catenary_cable(bm_c, (-2.26, -0.16, 0.84), (2.26, -0.16, 0.84), sag=0.42, radius=0.030, steps=14)
        add_catenary_cable(bm_d, (-2.26, 0.14, 0.84), (2.26, 0.14, 0.84), sag=0.52, radius=0.024, steps=14)
        add_catenary_cable(bm_d, (-2.24, -0.04, 0.86), (0.10, 0.06, 0.84), sag=0.34, radius=0.018, steps=10)
        add_catenary_cable(bm_c, (-0.10, 0.06, 0.84), (2.24, -0.06, 0.86), sag=0.38, radius=0.020, steps=10)
        # Dual hanging caged sodium-amber industrial work-lanterns
        for lx in (-1.38, 1.38):
            add_tube(bm_d, (lx, 0.0, 0.86), (lx, 0.0, 0.44), 0.016, segs=8)
            add_cyl(bm_s, (lx, 0.0, 0.42), 0.19, 0.08, 0.11, segs=14)
            add_cyl(bm_amb, (lx, 0.0, 0.32), 0.08, 0.065, 0.12, segs=12)
            add_torus(bm_d, (lx, 0.0, 0.30), 0.10, 0.010, major_s=14, minor_s=6)
        # Central suspended weathered Aurebesh sector sign plate
        for hx in (-0.64, 0.64):
            add_tube(bm_s, (hx, 0.0, 0.86), (hx, 0.0, 0.62), 0.014, segs=8)
        add_box(bm_d, (0.0, 0.0, 0.36), (1.58, 0.10, 0.56), bevel=0.015)
        add_quad(bm_sgn, (0.0, -0.056, 0.36), 1.44, 0.46, rot=(0.0, 0.0, 0.0))
        add_quad(bm_sgn, (0.0, 0.056, 0.36), 1.44, 0.46, rot=(0.0, 0.0, math.pi))

        objs = [o for o in [
            make_obj("arch_dark", bm_d, mats["dark_alloy"]),
            make_obj("arch_steel", bm_s, mats["durasteel"]),
            make_obj("arch_cable", bm_c, mats["copper"], smooth=True),
            make_obj("arch_ind", bm_ind, mats["industrial"]),
            make_obj("arch_lamp", bm_amb, mats["em_amber"], smooth=True),
            make_obj("arch_sign", bm_sgn, mats["reclaimed_sign"]),
        ] if o is not None]
        mat_extras = {
            "pr_nar_mat_reclaimed_sign": {"uv_scroll": [0.0, 0.0], "pulse_hz": 1.85, "emissive_boost": 1.28},
            "pr_nar_mat_em_amber": {"uv_scroll": [0.0, 0.0], "pulse_hz": 1.40, "emissive_boost": 1.25},
        }
        return objs, mat_extras

    # -----------------------------------------------------------------------
    # MODEL 9 (NEW): pr_nar_reclaimed_stall.glb — Lived-In Reclaimed Vendor Stall & Cargo
    # -----------------------------------------------------------------------
    def build_reclaimed_stall(tmp_dir: Path) -> tuple[list[bpy.types.Object], dict[str, dict]]:
        """
        Dense lived-in Hutt-Space reclaimed market kiosk & salvaged cargo stack (2.65 x 1.48 x 2.48 m,
        min_z = 0.0) for non-walkable alcoves/ledges across poor & landing-pad sectors.
        """
        mats = get_mats(tmp_dir, ["dark_alloy", "durasteel", "industrial", "corrugated", "canvas_tarp", "copper", "em_amber", "reclaimed_sign"])
        bm_d, bm_s, bm_ind, bm_cor, bm_tarp, bm_c, bm_amb, bm_sgn = (bmesh.new() for _ in range(8))

        # Heavy armored salvaged counter deck & base skid (front -Y, min_z = 0.0)
        add_box(bm_d, (-0.18, 0.0, 0.06), (1.76, 1.06, 0.12), bevel=0.015)
        add_box(bm_ind, (-0.18, 0.04, 0.50), (1.64, 0.90, 0.80), bevel=0.022)
        add_box(bm_s, (-0.18, -0.02, 0.94), (1.80, 1.04, 0.10), bevel=0.018)
        # Rear corner girder posts & cantilevered corrugated half-canopy overhead
        for sx in (-1.02, 0.66):
            add_box(bm_d, (sx, 0.44, 1.22), (0.10, 0.10, 2.38), bevel=0.01)
            add_tube(bm_s, (sx, 0.44, 2.36), (sx, -0.68, 2.08), 0.030, segs=8)
            add_tube(bm_d, (sx, 0.44, 1.65), (sx, -0.20, 2.20), 0.022, segs=8)
        # Corrugated scrap metal awning roof slab (sloped toward -Y)
        add_box(bm_cor, (-0.18, -0.10, 2.26), (1.96, 1.32, 0.06), bevel=0.01, rot=(0.24, 0.0, 0.0))
        # Draped weathered side windbreak tarp on left side
        add_box(bm_tarp, (-1.04, 0.08, 1.48), (0.04, 0.88, 1.18), bevel=0.006)
        # Countertop vendor clutter: small salvage crate, spare power cell, & fuel flasks
        add_box(bm_d, (-0.64, -0.06, 1.12), (0.44, 0.38, 0.28), bevel=0.015)
        add_cyl(bm_c, (0.28, -0.14, 1.14), 0.09, 0.08, 0.30, segs=12)
        add_cyl(bm_c, (0.48, -0.02, 1.12), 0.08, 0.08, 0.26, segs=12)
        # Stacked Vogga pressurized fuel drums & heavy cargo crate beside right end of stall!
        add_cyl(bm_c, (0.98, 0.16, 0.46), 0.22, 0.22, 0.92, segs=16)
        for rz in (0.20, 0.50, 0.78):
            add_torus(bm_d, (0.98, 0.16, rz), 0.23, 0.016, major_s=16, minor_s=6)
        add_box(bm_ind, (0.98, -0.34, 0.28), (0.58, 0.52, 0.56), bevel=0.018)
        add_box(bm_s, (0.96, -0.34, 0.68), (0.44, 0.40, 0.26), bevel=0.015, rot=(0.0, 0.0, 0.24))
        # Hanging sodium worklamp under canopy + flickering Aurebesh stall header sign
        add_tube(bm_d, (-0.18, -0.44, 2.16), (-0.18, -0.44, 1.88), 0.014, segs=8)
        add_cyl(bm_s, (-0.18, -0.44, 1.86), 0.16, 0.07, 0.09, segs=14)
        add_cyl(bm_amb, (-0.18, -0.44, 1.78), 0.07, 0.055, 0.10, segs=12)
        add_box(bm_d, (-0.18, -0.66, 2.26), (1.42, 0.09, 0.42), bevel=0.012)
        add_quad(bm_sgn, (-0.18, -0.712, 2.26), 1.32, 0.34, rot=(0.0, 0.0, 0.0))
        add_quad(bm_sgn, (-0.18, -0.608, 2.26), 1.32, 0.34, rot=(0.0, 0.0, math.pi))

        objs = [o for o in [
            make_obj("stl_dark", bm_d, mats["dark_alloy"]),
            make_obj("stl_steel", bm_s, mats["durasteel"]),
            make_obj("stl_ind", bm_ind, mats["industrial"]),
            make_obj("stl_corr", bm_cor, mats["corrugated"]),
            make_obj("stl_tarp", bm_tarp, mats["canvas_tarp"]),
            make_obj("stl_copper", bm_c, mats["copper"], smooth=True),
            make_obj("stl_lamp", bm_amb, mats["em_amber"], smooth=True),
            make_obj("stl_sign", bm_sgn, mats["reclaimed_sign"]),
        ] if o is not None]
        mat_extras = {
            "pr_nar_mat_reclaimed_sign": {"uv_scroll": [0.0, 0.0], "pulse_hz": 1.35, "emissive_boost": 1.28},
            "pr_nar_mat_em_amber": {"uv_scroll": [0.0, 0.0], "pulse_hz": 1.15, "emissive_boost": 1.25},
        }
        return objs, mat_extras

    # --- Grounding (`min_z = 0.0`) & GLB Export with `odyssey_z_up = true` + per-material extras ---

    def ground_min_z(objs: list[bpy.types.Object]) -> tuple[tuple[float, float, float], tuple[float, float, float]]:
        min_x = min_y = min_z = 1e9
        max_x = max_y = max_z = -1e9
        for obj in objs:
            for v in obj.data.vertices:
                co = obj.matrix_world @ v.co
                min_x, max_x = min(min_x, co.x), max(max_x, co.x)
                min_y, max_y = min(min_y, co.y), max(max_y, co.y)
                min_z, max_z = min(min_z, co.z), max(max_z, co.z)
        if abs(min_z) > 1e-5:
            for obj in objs:
                for v in obj.data.vertices:
                    v.co.z -= min_z
            max_z -= min_z
            min_z = 0.0
        return (min_x, min_y, min_z), (max_x, max_y, max_z)

    def patch_glb_extras(glb_path: Path, mat_extras: dict[str, dict]) -> None:
        raw = glb_path.read_bytes()
        assert raw[:4] == b"glTF"
        jlen = struct.unpack("<I", raw[12:16])[0]
        g = json.loads(raw[20 : 20 + jlen].decode("utf-8"))
        blen = struct.unpack("<I", raw[20 + jlen : 24 + jlen])[0]
        bin_buf = raw[28 + jlen : 28 + jlen + blen]

        g.setdefault("asset", {}).setdefault("extras", {})["odyssey_z_up"] = True
        g.setdefault("extras", {})["odyssey_z_up"] = True
        if g.get("scenes"):
            g["scenes"][0].setdefault("extras", {})["odyssey_z_up"] = True

        # Attach explicit per-material `uv_scroll`, `pulse_hz`, `emissive_boost` extras
        # and enforce Entry #153 bloom-safe emissive clamp (`emissiveFactor <= 0.72`, `emissiveStrength <= 1.0`).
        for m in g.get("materials", []):
            mname = m.get("name", "")
            if mname in mat_extras:
                m.setdefault("extras", {}).update(mat_extras[mname])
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
        with glb_path.open("wb") as f:
            f.write(struct.pack("<4sII", b"glTF", 2, total_len))
            f.write(struct.pack("<I4s", len(json_bytes), b"JSON"))
            f.write(json_bytes)
            f.write(struct.pack("<I4s", len(bin_buf), b"BIN\x00"))
            f.write(bin_buf)

    def export_glb(objs: list[bpy.types.Object], out_path: Path, mat_extras: dict[str, dict]) -> tuple[tuple[float, float, float], tuple[float, float, float]]:
        bmin, bmax = ground_min_z(objs)
        out_path.parent.mkdir(parents=True, exist_ok=True)
        bpy.ops.object.select_all(action="DESELECT")
        for o in objs:
            o.select_set(True)
        bpy.context.view_layer.objects.active = objs[0]
        bpy.ops.export_scene.gltf(
            filepath=str(out_path),
            export_format="GLB",
            use_selection=True,
            export_yup=False,
            export_apply=True,
            export_texcoords=True,
            export_normals=True,
            export_tangents=True,
            export_materials="EXPORT",
            export_image_format="AUTO",
        )
        patch_glb_extras(out_path, mat_extras)
        return bmin, bmax

    print("Generating procedural PBR texture library for Blender 4.5 Nar Shaddaa props...")
    init_texture_arrays()

    builders = [
        ("pr_nar_neon_marquee", build_neon_marquee),
        ("pr_nar_neon_pillar", build_neon_pillar),
        ("pr_nar_shanty_awning", build_shanty_awning),
        ("pr_nar_bounty_kiosk", build_bounty_kiosk),
        ("pr_nar_vent_stack", build_vent_stack),
        ("pr_nar_speeder", build_speeder),
        ("pr_nar_holo_billboard", build_holo_billboard),
        ("pr_nar_cable_arch", build_cable_arch),
        ("pr_nar_reclaimed_stall", build_reclaimed_stall),
    ]

    with tempfile.TemporaryDirectory(prefix="pr_nar_glb_") as td:
        tmp_dir = Path(td)
        for stem, fn in builders:
            clear_scene()
            objs, mat_extras = fn(tmp_dir)
            out_glb = models_dir / f"{stem}.glb"
            bmin, bmax = export_glb(objs, out_glb, mat_extras)
            sx, sy, sz = bmax[0] - bmin[0], bmax[1] - bmin[1], bmax[2] - bmin[2]
            kb = out_glb.stat().st_size / 1024.0
            print(
                f"  wrote {out_glb.name:28s} ({kb:6.1f} KB) | "
                f"size=({sx:.3f}, {sy:.3f}, {sz:.3f}) | "
                f"min=({bmin[0]:.3f}, {bmin[1]:.3f}, {bmin[2]:.3f}) max=({bmax[0]:.3f}, {bmax[1]:.3f}, {bmax[2]:.3f})"
            )


def main() -> int:
    argv = sys.argv[sys.argv.index("--") + 1 :] if "--" in sys.argv else sys.argv[1:]
    ap = argparse.ArgumentParser(description="Build Project Redemption Lore-Accurate Nar Shaddaa Assets")
    ap.add_argument("--pack-dir", type=Path, default=Path(__file__).resolve().parents[2] / "pack")
    ap.add_argument("--textures-only", action="store_true", help="Only build pack/textures/pr_nar_*.png (no Blender needed)")
    ap.add_argument("--models-only", action="store_true", help="Only build pack/models/pr_nar_*.glb (run inside Blender 4.5)")
    args = ap.parse_args(argv)

    pack_dir = args.pack_dir.resolve()
    if not args.models_only:
        generate_all_textures(pack_dir / "textures")
    if not args.textures_only:
        _build_all_blender_models(pack_dir / "models")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
