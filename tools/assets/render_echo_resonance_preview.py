#!/usr/bin/env python3
"""
Project Redemption -- Echo Galaxy Map Force Sight Resonance Flashpoints Visual QA Renderer.

Generates a high-resolution 1920x1080 4-panel visual QA contact sheet matching the exact
retail KOTOR II `galaxymap_p.gui` planet UVs (`3D_PlanetDisplay` = 532x214), color palettes,
Bezier causal tether geometry, tilted Citadel Orbital Ring, Apex `RES_PALINDROME` convergence
crown, and pure-ASCII KOTOR II tactical tooltip implemented live in `engine/render/src/echo_map.rs`:

  Panel 1: Pre-Force-Sight Baseline (`Dormant` dashed slate rings, G0-T0 Shadow Network Locked)
  Panel 2: Early Force Sight (`232tel` Tank Golem INT >= 16 -> `Sensed` gold/amethyst beacons)
  Panel 3: Midgame `Active` Causal Tether Arcs + Tooltip (G0-T0 Shadow Network Active)
  Panel 4: Apex `RES_PALINDROME` Convergence Over Telos (G0-T0 Shadow Network Ascendant)

Strictly pure 7-bit ASCII (zero non-ASCII bytes >= 0x80) and bloom-safe intensities (<= 0.78).
"""

from __future__ import annotations

import argparse
import math
from pathlib import Path
from typing import Dict, List, Optional, Tuple

import numpy as np
from PIL import Image, ImageDraw, ImageFont

# ---------------------------------------------------------------------------
# Retail KOTOR II `galaxymap_p.gui` Ground-Truth Planet UVs (`3D_PlanetDisplay`)
# ---------------------------------------------------------------------------
PLANET_DANTOOINE = 0
PLANET_DXUN = 1
PLANET_KORRIBAN = 3
PLANET_M478 = 4
PLANET_MALACHOR_V = 5
PLANET_NAR_SHADDAA = 6
PLANET_ONDERON = 7
PLANET_PERAGUS = 8
PLANET_TELOS = 9
PLANET_CITADEL = 10

PLANET_SPECS: Dict[int, Dict[str, object]] = {
    PLANET_DANTOOINE: {
        "name": "DANTOOINE",
        "uv": (0.6598, 0.0748),
        "radius": 9.5,
        "rgb": (118, 178, 146),
        "label_off": (14, -4),
    },
    PLANET_DXUN: {
        "name": "DXUN",
        "uv": (0.5508, 0.5841),
        "radius": 7.5,
        "rgb": (116, 152, 92),
        "label_off": (-44, 11),
    },
    PLANET_KORRIBAN: {
        "name": "KORRIBAN",
        "uv": (0.8477, 0.3131),
        "radius": 10.0,
        "rgb": (182, 86, 62),
        "label_off": (-68, -22),
    },
    PLANET_M478: {
        "name": "M4-78",
        "uv": (0.8308, 0.1075),
        "radius": 8.0,
        "rgb": (132, 150, 176),
        "label_off": (14, -4),
    },
    PLANET_MALACHOR_V: {
        "name": "MALACHOR V",
        "uv": (0.2707, 0.2710),
        "radius": 10.5,
        "rgb": (138, 102, 166),
        "label_off": (16, -8),
    },
    PLANET_NAR_SHADDAA: {
        "name": "NAR SHADDAA",
        "uv": (0.6617, 0.8271),
        "radius": 10.5,
        "rgb": (204, 164, 96),
        "label_off": (-94, 12),
    },
    PLANET_ONDERON: {
        "name": "ONDERON",
        "uv": (0.5883, 0.5467),
        "radius": 10.0,
        "rgb": (108, 168, 198),
        "label_off": (16, -16),
    },
    PLANET_PERAGUS: {
        "name": "PERAGUS II",
        "uv": (0.1805, 0.7664),
        "radius": 9.0,
        "rgb": (176, 126, 92),
        "label_off": (-34, 15),
    },
    PLANET_TELOS: {
        "name": "TELOS / CITADEL",
        "uv": (0.3515, 0.6916),
        "radius": 11.0,
        "rgb": (96, 186, 174),
        "label_off": (-48, 22),
    },
}

# Exact 5x7 uppercase bitmap font synced 1:1 with `engine/render/src/echo_map.rs`
GLYPHS_5X7: Dict[str, List[int]] = {
    "A": [0x0E, 0x11, 0x11, 0x1F, 0x11, 0x11, 0x11],
    "B": [0x1E, 0x11, 0x11, 0x1E, 0x11, 0x11, 0x1E],
    "C": [0x0E, 0x11, 0x10, 0x10, 0x10, 0x11, 0x0E],
    "D": [0x1E, 0x11, 0x11, 0x11, 0x11, 0x11, 0x1E],
    "E": [0x1F, 0x10, 0x10, 0x1E, 0x10, 0x10, 0x1F],
    "F": [0x1F, 0x10, 0x10, 0x1E, 0x10, 0x10, 0x10],
    "G": [0x0E, 0x11, 0x10, 0x17, 0x11, 0x11, 0x0E],
    "H": [0x11, 0x11, 0x11, 0x1F, 0x11, 0x11, 0x11],
    "I": [0x0E, 0x04, 0x04, 0x04, 0x04, 0x04, 0x0E],
    "J": [0x07, 0x02, 0x02, 0x02, 0x12, 0x12, 0x0C],
    "K": [0x11, 0x12, 0x14, 0x18, 0x14, 0x12, 0x11],
    "L": [0x10, 0x10, 0x10, 0x10, 0x10, 0x10, 0x1F],
    "M": [0x11, 0x1B, 0x15, 0x15, 0x11, 0x11, 0x11],
    "N": [0x11, 0x19, 0x15, 0x13, 0x11, 0x11, 0x11],
    "O": [0x0E, 0x11, 0x11, 0x11, 0x11, 0x11, 0x0E],
    "P": [0x1E, 0x11, 0x11, 0x1E, 0x10, 0x10, 0x10],
    "Q": [0x0E, 0x11, 0x11, 0x11, 0x15, 0x12, 0x0D],
    "R": [0x1E, 0x11, 0x11, 0x1E, 0x14, 0x12, 0x11],
    "S": [0x0F, 0x10, 0x10, 0x0E, 0x01, 0x01, 0x1E],
    "T": [0x1F, 0x04, 0x04, 0x04, 0x04, 0x04, 0x04],
    "U": [0x11, 0x11, 0x11, 0x11, 0x11, 0x11, 0x0E],
    "V": [0x11, 0x11, 0x11, 0x11, 0x11, 0x0A, 0x04],
    "W": [0x11, 0x11, 0x11, 0x15, 0x15, 0x1B, 0x11],
    "X": [0x11, 0x11, 0x0A, 0x04, 0x0A, 0x11, 0x11],
    "Y": [0x11, 0x11, 0x0A, 0x04, 0x04, 0x04, 0x04],
    "Z": [0x1F, 0x01, 0x02, 0x04, 0x08, 0x10, 0x1F],
    "0": [0x0E, 0x11, 0x13, 0x15, 0x19, 0x11, 0x0E],
    "1": [0x04, 0x0C, 0x04, 0x04, 0x04, 0x04, 0x0E],
    "2": [0x0E, 0x11, 0x01, 0x06, 0x08, 0x10, 0x1F],
    "3": [0x1E, 0x01, 0x01, 0x0E, 0x01, 0x01, 0x1E],
    "4": [0x02, 0x06, 0x0A, 0x12, 0x1F, 0x02, 0x02],
    "5": [0x1F, 0x10, 0x1E, 0x01, 0x01, 0x11, 0x0E],
    "6": [0x0E, 0x10, 0x1E, 0x11, 0x11, 0x11, 0x0E],
    "7": [0x1F, 0x01, 0x02, 0x04, 0x08, 0x08, 0x08],
    "8": [0x0E, 0x11, 0x11, 0x0E, 0x11, 0x11, 0x0E],
    "9": [0x0E, 0x11, 0x11, 0x0F, 0x01, 0x01, 0x0E],
    ":": [0x00, 0x04, 0x04, 0x00, 0x04, 0x04, 0x00],
    "-": [0x00, 0x00, 0x00, 0x1F, 0x00, 0x00, 0x00],
    "+": [0x00, 0x04, 0x04, 0x1F, 0x04, 0x04, 0x00],
    ">": [0x10, 0x08, 0x04, 0x02, 0x04, 0x08, 0x10],
    "<": [0x02, 0x04, 0x08, 0x10, 0x08, 0x04, 0x02],
    "(": [0x02, 0x04, 0x08, 0x08, 0x08, 0x04, 0x02],
    ")": [0x08, 0x04, 0x02, 0x02, 0x02, 0x04, 0x08],
    "'": [0x04, 0x04, 0x08, 0x00, 0x00, 0x00, 0x00],
    "&": [0x0C, 0x12, 0x14, 0x08, 0x15, 0x12, 0x0D],
    "!": [0x04, 0x04, 0x04, 0x04, 0x04, 0x00, 0x04],
    "%": [0x19, 0x19, 0x02, 0x04, 0x08, 0x13, 0x13],
    "_": [0x00, 0x00, 0x00, 0x00, 0x00, 0x00, 0x1F],
    "*": [0x00, 0x04, 0x15, 0x0E, 0x15, 0x04, 0x00],
    ".": [0x00, 0x00, 0x00, 0x00, 0x00, 0x0C, 0x0C],
    "/": [0x01, 0x02, 0x02, 0x04, 0x08, 0x08, 0x10],
    "|": [0x04, 0x04, 0x04, 0x04, 0x04, 0x04, 0x04],
    "[": [0x0E, 0x08, 0x08, 0x08, 0x08, 0x08, 0x0E],
    "]": [0x0E, 0x02, 0x02, 0x02, 0x02, 0x02, 0x0E],
    ",": [0x00, 0x00, 0x00, 0x00, 0x04, 0x04, 0x08],
}

# Bloom-safe resonance palettes synced with `echo_map.rs`
COL_DORMANT_DIM = (0.38, 0.50, 0.72)
COL_DORMANT_SEED = (0.52, 0.62, 0.86)
COL_SENSED_GOLD = (0.98, 0.80, 0.34)
COL_SENSED_AMETHYST = (0.76, 0.44, 0.98)
COL_ACT_CYAN = (0.46, 0.88, 0.96)
COL_ACT_AMETHYST = (0.88, 0.54, 0.98)
COL_ACT_CRIMSON = (0.96, 0.34, 0.28)
COL_ACT_VIOLET = (0.82, 0.42, 0.98)
COL_PAL_GOLD = (0.98, 0.80, 0.36)
COL_PAL_AMETHYST = (0.84, 0.44, 0.98)


def load_ui_font(size: int, bold: bool = False) -> ImageFont.ImageFont:
    candidates = (
        [
            "C:/Windows/Fonts/consolab.ttf",
            "C:/Windows/Fonts/segoeuib.ttf",
            "C:/Windows/Fonts/arialbd.ttf",
        ]
        if bold
        else [
            "C:/Windows/Fonts/consola.ttf",
            "C:/Windows/Fonts/segoeui.ttf",
            "C:/Windows/Fonts/arial.ttf",
        ]
    )
    for path in candidates:
        if Path(path).is_file():
            try:
                return ImageFont.truetype(path, size)
            except OSError:
                continue
    return ImageFont.load_default()


def planet_cluster(planet: int) -> int:
    return PLANET_TELOS if planet == PLANET_CITADEL else planet


def planet_px(planet: int, w: int, h: int) -> Tuple[float, float]:
    spec = PLANET_SPECS[planet_cluster(planet)]
    u, v = spec["uv"]  # type: ignore[misc]
    return float(u) * w, float(v) * h


# ---------------------------------------------------------------------------
# Vectorized Float-RGB Additive & Alpha Raster Primitives (1:1 with Rust)
# ---------------------------------------------------------------------------
def add_radial_halo(
    buf: np.ndarray,
    cx: float,
    cy: float,
    radius: float,
    rgb: Tuple[float, float, float],
    strength: float,
) -> None:
    h, w, _ = buf.shape
    r_i = int(math.ceil(radius))
    x0 = max(0, int(math.floor(cx)) - r_i)
    x1 = min(w - 1, int(math.ceil(cx)) + r_i)
    y0 = max(0, int(math.floor(cy)) - r_i)
    y1 = min(h - 1, int(math.ceil(cy)) + r_i)
    if x1 < x0 or y1 < y0:
        return
    xs = np.arange(x0, x1 + 1, dtype=np.float32) + 0.5 - cx
    ys = np.arange(y0, y1 + 1, dtype=np.float32) + 0.5 - cy
    d2 = ys[:, None] ** 2 + xs[None, :] ** 2
    r2 = max(1.0, radius * radius)
    mask = d2 <= r2
    t = np.zeros_like(d2)
    t[mask] = 1.0 - np.sqrt(d2[mask] / r2)
    a = (t * t * strength)[..., None]
    buf[y0 : y1 + 1, x0 : x1 + 1] += a * np.array(rgb, dtype=np.float32)


def add_thin_ring(
    buf: np.ndarray,
    cx: float,
    cy: float,
    radius: float,
    thickness: float,
    rgb: Tuple[float, float, float],
    alpha: float,
) -> None:
    h, w, _ = buf.shape
    pad = int(math.ceil(radius + thickness * 2.5 + 2.0))
    x0 = max(0, int(math.floor(cx)) - pad)
    x1 = min(w - 1, int(math.ceil(cx)) + pad)
    y0 = max(0, int(math.floor(cy)) - pad)
    y1 = min(h - 1, int(math.ceil(cy)) + pad)
    if x1 < x0 or y1 < y0:
        return
    xs = np.arange(x0, x1 + 1, dtype=np.float32) + 0.5 - cx
    ys = np.arange(y0, y1 + 1, dtype=np.float32) + 0.5 - cy
    dist = np.hypot(ys[:, None], xs[None, :])
    delta = np.abs(dist - radius)
    inv_s = 1.0 / max(0.25, thickness * thickness)
    a = np.where(delta < thickness * 2.4, np.exp(-delta * delta * inv_s) * alpha, 0.0)
    buf[y0 : y1 + 1, x0 : x1 + 1] += a[..., None] * np.array(rgb, dtype=np.float32)


def add_dashed_ring(
    buf: np.ndarray,
    cx: float,
    cy: float,
    radius: float,
    thickness: float,
    dashes: int,
    phase: float,
    rgb: Tuple[float, float, float],
    alpha: float,
) -> None:
    h, w, _ = buf.shape
    pad = int(math.ceil(radius + thickness * 2.5 + 2.0))
    x0 = max(0, int(math.floor(cx)) - pad)
    x1 = min(w - 1, int(math.ceil(cx)) + pad)
    y0 = max(0, int(math.floor(cy)) - pad)
    y1 = min(h - 1, int(math.ceil(cy)) + pad)
    if x1 < x0 or y1 < y0:
        return
    xs = np.arange(x0, x1 + 1, dtype=np.float32) + 0.5 - cx
    ys = np.arange(y0, y1 + 1, dtype=np.float32) + 0.5 - cy
    dist = np.hypot(ys[:, None], xs[None, :])
    delta = np.abs(dist - radius)
    ang = np.arctan2(ys[:, None], xs[None, :]) + phase
    wave = np.sin(ang * float(max(4, dashes)))
    dash_mask = np.clip((wave + 0.10) / 0.35, 0.0, 1.0)
    inv_s = 1.0 / max(0.25, thickness * thickness)
    a = np.where(delta < thickness * 2.2, np.exp(-delta * delta * inv_s) * alpha * dash_mask, 0.0)
    buf[y0 : y1 + 1, x0 : x1 + 1] += a[..., None] * np.array(rgb, dtype=np.float32)


def add_diamond_beacon(
    buf: np.ndarray,
    cx: float,
    cy: float,
    radius: float,
    thickness: float,
    rgb: Tuple[float, float, float],
    alpha: float,
) -> None:
    h, w, _ = buf.shape
    pad = int(math.ceil(radius + thickness * 2.4 + 2.0))
    x0 = max(0, int(math.floor(cx)) - pad)
    x1 = min(w - 1, int(math.ceil(cx)) + pad)
    y0 = max(0, int(math.floor(cy)) - pad)
    y1 = min(h - 1, int(math.ceil(cy)) + pad)
    if x1 < x0 or y1 < y0:
        return
    xs = np.abs(np.arange(x0, x1 + 1, dtype=np.float32) + 0.5 - cx)
    ys = np.abs(np.arange(y0, y1 + 1, dtype=np.float32) + 0.5 - cy)
    delta = np.abs((xs[None, :] + ys[:, None]) - radius)
    inv_s = 1.0 / max(0.25, thickness * thickness)
    a = np.where(delta < thickness * 2.1, np.exp(-delta * delta * inv_s) * alpha, 0.0)
    buf[y0 : y1 + 1, x0 : x1 + 1] += a[..., None] * np.array(rgb, dtype=np.float32)


def add_soft_dot(
    buf: np.ndarray,
    cx: float,
    cy: float,
    radius: float,
    rgb: Tuple[float, float, float],
    alpha: float,
) -> None:
    h, w, _ = buf.shape
    r_i = max(1, int(math.ceil(radius)))
    x0 = max(0, int(math.floor(cx)) - r_i)
    x1 = min(w - 1, int(math.ceil(cx)) + r_i)
    y0 = max(0, int(math.floor(cy)) - r_i)
    y1 = min(h - 1, int(math.ceil(cy)) + r_i)
    if x1 < x0 or y1 < y0:
        return
    xs = np.arange(x0, x1 + 1, dtype=np.float32) + 0.5 - cx
    ys = np.arange(y0, y1 + 1, dtype=np.float32) + 0.5 - cy
    d2 = ys[:, None] ** 2 + xs[None, :] ** 2
    r2 = max(0.5, radius * radius)
    a = np.where(d2 <= r2, np.power(np.clip(1.0 - d2 / r2, 0.0, 1.0), 1.3) * alpha, 0.0)
    buf[y0 : y1 + 1, x0 : x1 + 1] += a[..., None] * np.array(rgb, dtype=np.float32)


def add_segment(
    buf: np.ndarray,
    p0: Tuple[float, float],
    p1: Tuple[float, float],
    rgb: Tuple[float, float, float],
    alpha: float,
    thickness: float = 1.1,
) -> None:
    dist = math.hypot(p1[0] - p0[0], p1[1] - p0[1])
    steps = max(2, int(math.ceil(dist * 1.4)))
    for i in range(steps + 1):
        t = i / steps
        x = p0[0] + (p1[0] - p0[0]) * t
        y = p0[1] + (p1[1] - p0[1]) * t
        add_soft_dot(buf, x, y, thickness, rgb, alpha * 0.55)


def add_star_flare(
    buf: np.ndarray,
    cx: float,
    cy: float,
    length: float,
    rgb: Tuple[float, float, float],
    strength: float,
    sc: float,
) -> None:
    steps = max(6, int(math.ceil(length)))
    for dx, dy in ((1.0, 0.0), (-1.0, 0.0), (0.0, 1.0), (0.0, -1.0)):
        for s in range(1, steps + 1):
            frac = s / steps
            a = ((1.0 - frac) ** 1.65) * strength
            add_soft_dot(buf, cx + dx * s, cy + dy * s, 1.15 * sc, rgb, a * 0.60)


def add_tilted_orbital_ring(
    buf: np.ndarray,
    cx: float,
    cy: float,
    rx: float,
    ry: float,
    tilt_rad: float,
    rgb: Tuple[float, float, float],
    alpha: float,
    time_s: float,
    seed: float,
    orbs: int,
    sc: float,
) -> None:
    st = math.sin(tilt_rad)
    ct = math.cos(tilt_rad)
    steps = 128
    tau = math.tau
    for i in range(steps):
        a = (i / steps) * tau
        lx = math.cos(a) * rx
        ly = math.sin(a) * ry
        px = cx + lx * ct - ly * st
        py = cy + lx * st + ly * ct
        shimmer = 0.68 + 0.32 * math.sin(a * 6.0 - time_s * 3.8 + seed)
        add_soft_dot(buf, px, py, 2.3 * sc, rgb, min(0.24, alpha * 0.25 * shimmer))
        add_soft_dot(buf, px, py, 1.15 * sc, rgb, min(0.72, alpha * 0.66 * shimmer))
    orb_col = (
        min(1.0, rgb[0] * 0.45 + 0.55),
        min(1.0, rgb[1] * 0.45 + 0.50),
        min(1.0, rgb[2] * 0.45 + 0.35),
    )
    for k in range(orbs):
        ang = time_s * 1.65 + seed + (k / max(1, orbs)) * tau
        lx = math.cos(ang) * rx
        ly = math.sin(ang) * ry
        ox = cx + lx * ct - ly * st
        oy = cy + lx * st + ly * ct
        add_soft_dot(buf, ox, oy, 3.6 * sc, orb_col, min(0.76, alpha * 1.05))


def add_causal_tether_arc(
    buf: np.ndarray,
    p0: Tuple[float, float],
    p1: Tuple[float, float],
    arch_px: float,
    rgb: Tuple[float, float, float],
    time_s: float,
    seed: float,
    active: bool,
    sc: float,
) -> None:
    dx = p1[0] - p0[0]
    dy = p1[1] - p0[1]
    dist = max(1.0, math.hypot(dx, dy))
    nx = -dy / dist
    ny = dx / dist
    ctrl = ((p0[0] + p1[0]) * 0.5 + nx * arch_px, (p0[1] + p1[1]) * 0.5 + ny * arch_px)

    def bezier(t: float) -> Tuple[float, float]:
        u = 1.0 - t
        return (
            u * u * p0[0] + 2.0 * u * t * ctrl[0] + t * t * p1[0],
            u * u * p0[1] + 2.0 * u * t * ctrl[1] + t * t * p1[1],
        )

    steps = max(36, min(200, int(dist / (1.45 * sc))))
    core_rgb = (
        min(1.0, rgb[0] * 0.72 + 0.28),
        min(1.0, rgb[1] * 0.72 + 0.26),
        min(1.0, rgb[2] * 0.72 + 0.18),
    )
    pulse_rgb = (
        min(1.0, rgb[0] * 0.35 + 0.65),
        min(1.0, rgb[1] * 0.35 + 0.60),
        min(1.0, rgb[2] * 0.35 + 0.42),
    )
    for i in range(steps + 1):
        t = i / steps
        end_fade = min(1.0, t * 14.0) * min(1.0, (1.0 - t) * 14.0)
        if end_fade <= 0.02:
            continue
        x, y = bezier(t)
        if active:
            shimmer = 0.64 + 0.36 * math.sin(t * 24.0 - time_s * 5.2 + seed)
            add_soft_dot(buf, x, y, 2.9 * sc, rgb, min(0.11, 0.068 * shimmer * end_fade))
            add_soft_dot(buf, x, y, 1.15 * sc, core_rgb, min(0.36, 0.27 * shimmer * end_fade))
        else:
            dash = math.sin(t * 34.0 - time_s * 2.2 + seed)
            if dash > 0.15:
                dm = min(1.0, (dash - 0.15) / 0.35)
                add_soft_dot(buf, x, y, 1.25 * sc, rgb, 0.24 * dm * end_fade)

    if active:
        for k in range(2):
            head_t = (time_s * 0.36 + seed * 0.23 + k * 0.5) % 1.0
            for trail in range(7):
                tt = head_t - trail * 0.018
                if tt < 0.02 or tt > 0.98:
                    continue
                fade = (1.0 - trail / 7.0) ** 1.65
                px, py = bezier(tt)
                rad = (3.2 if trail == 0 else 1.9) * sc
                add_soft_dot(buf, px, py, rad, pulse_rgb, min(0.70, 0.64 * fade))


def add_palindrome_convergence(
    buf: np.ndarray,
    cx: float,
    cy: float,
    sc: float,
    time_s: float,
) -> None:
    pulse = 0.5 + 0.5 * math.sin(time_s * 2.8)
    add_radial_halo(buf, cx, cy, (30.0 + 3.0 * pulse) * sc, COL_PAL_AMETHYST, 0.40)
    add_tilted_orbital_ring(
        buf, cx, cy, 30.0 * sc, 12.5 * sc, -0.36, COL_PAL_AMETHYST, 0.72, time_s, 0.4, 2, sc
    )
    add_tilted_orbital_ring(
        buf, cx, cy, 30.0 * sc, 12.5 * sc, 0.36, COL_PAL_GOLD, 0.70, -time_s * 0.85, 2.1, 2, sc
    )
    add_thin_ring(buf, cx, cy, (23.5 + 1.5 * pulse) * sc, 1.35 * sc, COL_PAL_GOLD, 0.58)
    diag = (22.0 + 3.0 * pulse) * sc
    for dx, dy in ((0.707, 0.707), (-0.707, 0.707), (0.707, -0.707), (-0.707, -0.707)):
        add_segment(
            buf,
            (cx + dx * 8.5 * sc, cy + dy * 8.5 * sc),
            (cx + dx * diag, cy + dy * diag),
            COL_PAL_GOLD,
            0.54,
            1.2 * sc,
        )


def draw_text_5x7_arr(
    img_u8: np.ndarray,
    x0: int,
    y0: int,
    text: str,
    rgb: Tuple[int, int, int],
    scale: int = 1,
) -> None:
    h, w, _ = img_u8.shape
    cx = x0
    for ch in text.upper():
        g = GLYPHS_5X7.get(ch)
        if g is not None:
            for ry, bits in enumerate(g):
                for rx in range(5):
                    if (bits >> (4 - rx)) & 1:
                        py0 = y0 + ry * scale
                        px0 = cx + rx * scale
                        py1 = min(h, py0 + scale)
                        px1 = min(w, px0 + scale)
                        if py0 >= 0 and px0 >= 0 and py0 < py1 and px0 < px1:
                            img_u8[py0:py1, px0:px1] = rgb
        cx += 6 * scale


# ---------------------------------------------------------------------------
# Starfield Backdrop + Diegetic Retail Planet Globes
# ---------------------------------------------------------------------------
def build_starfield_backdrop(w: int, h: int, force_sight_on: bool) -> np.ndarray:
    yy, xx = np.mgrid[0:h, 0:w].astype(np.float32)
    nx = (xx / w - 0.5) * 2.0
    ny = (yy / h - 0.5) * 2.0

    # Deep Old Republic astral navy gradient + subtle diagonal galactic dust band
    vig = np.clip(1.0 - (nx * nx * 0.28 + ny * ny * 0.34), 0.35, 1.0)
    band = np.exp(-((ny + 0.32 * nx - 0.08) ** 2) / 0.16)
    swirl = 0.5 + 0.5 * np.sin(nx * 3.8 + ny * 2.6) * np.cos(nx * 2.1 - ny * 4.2)

    r = (0.020 + 0.030 * band * swirl) * vig
    g = (0.034 + 0.050 * band * swirl) * vig
    b = (0.072 + 0.095 * band * (0.6 + 0.4 * swirl)) * vig

    if force_sight_on:
        # Subtle Force Sight astral twilight tint (matching echo_map.rs step 1)
        r = r * 0.78 + 0.042 * vig
        g = g * 0.74 + 0.024 * vig
        b = b * 0.94 + 0.086 * vig

    buf = np.stack([r, g, b], axis=-1).astype(np.float32)

    # Subtle hyperlane astrogation grid lines (faint KOTOR II holo coordinate tick grid)
    for gx in range(1, 8):
        px = int(w * gx / 8)
        buf[:, px : px + 1] += np.array([0.014, 0.030, 0.046], dtype=np.float32)
    for gy in range(1, 4):
        py = int(h * gy / 4)
        buf[py : py + 1, :] += np.array([0.014, 0.030, 0.046], dtype=np.float32)

    # Deterministic crisp multi-magnitude starfield
    rng = np.random.default_rng(3951)
    for _ in range(360):
        sx = int(rng.integers(2, w - 2))
        sy = int(rng.integers(2, h - 2))
        mag = float(rng.uniform(0.18, 0.82))
        tint = rng.choice([0, 1, 2], p=[0.6, 0.25, 0.15])
        if tint == 0:
            col = (mag * 0.86, mag * 0.92, mag)
        elif tint == 1:
            col = (mag, mag * 0.88, mag * 0.70)
        else:
            col = (mag * 0.74, mag * 0.84, mag)
        buf[sy, sx] += col
        if mag > 0.62:
            buf[sy, max(0, sx - 1)] += tuple(c * 0.35 for c in col)
            buf[sy, min(w - 1, sx + 1)] += tuple(c * 0.35 for c in col)
            buf[max(0, sy - 1), sx] += tuple(c * 0.35 for c in col)
            buf[min(h - 1, sy + 1), sx] += tuple(c * 0.35 for c in col)

    return buf


def draw_planets_layer(
    buf: np.ndarray,
    sc: float,
    selected_planet: int,
    force_sight_on: bool,
) -> None:
    h, w, _ = buf.shape
    for pid, spec in PLANET_SPECS.items():
        cx, cy = planet_px(pid, w, h)
        rad = float(spec["radius"]) * sc  # type: ignore[arg-type]
        pr, pg, pb = spec["rgb"]  # type: ignore[misc]
        base = np.array([pr / 255.0, pg / 255.0, pb / 255.0], dtype=np.float32)

        r_i = int(math.ceil(rad + 2))
        x0 = max(0, int(math.floor(cx)) - r_i)
        x1 = min(w - 1, int(math.ceil(cx)) + r_i)
        y0 = max(0, int(math.floor(cy)) - r_i)
        y1 = min(h - 1, int(math.ceil(cy)) + r_i)
        xs = (np.arange(x0, x1 + 1, dtype=np.float32) + 0.5 - cx) / rad
        ys = (np.arange(y0, y1 + 1, dtype=np.float32) + 0.5 - cy) / rad
        r2 = xs[None, :] ** 2 + ys[:, None] ** 2
        inside = r2 <= 1.0
        nz = np.sqrt(np.clip(1.0 - r2, 0.0, 1.0))
        ndotl = np.clip(-xs[None, :] * 0.55 - ys[:, None] * 0.55 + nz * 0.72, 0.14, 1.0)
        rim = np.power(1.0 - nz, 2.2) * 0.35
        shade = (ndotl[..., None] * base + rim[..., None] * (base * 0.6 + 0.4))
        edge_aa = np.clip((1.0 - np.sqrt(np.clip(r2, 0.0, 4.0))) * rad * 0.9, 0.0, 1.0)
        a = np.where(inside, edge_aa, 0.0)[..., None]
        region = buf[y0 : y1 + 1, x0 : x1 + 1]
        buf[y0 : y1 + 1, x0 : x1 + 1] = region * (1.0 - a) + shade * a

        if planet_cluster(pid) == planet_cluster(selected_planet):
            if force_sight_on:
                add_thin_ring(buf, cx, cy, 19.5 * sc, 1.15 * sc, (0.94, 0.96, 1.0), 0.46)
            else:
                # Subtle 4-corner tactical cursor brackets in pre-Force-Sight baseline so Dormant ring dominates
                br = 18.0 * sc
                leg = 5.0 * sc
                col_c = (0.64, 0.78, 0.94)
                for sx, sy in ((-1.0, -1.0), (1.0, -1.0), (-1.0, 1.0), (1.0, 1.0)):
                    p_c = (cx + sx * br, cy + sy * br)
                    add_segment(buf, p_c, (p_c[0] - sx * leg, p_c[1]), col_c, 0.55, 1.0 * sc)
                    add_segment(buf, p_c, (p_c[0], p_c[1] - sy * leg), col_c, 0.55, 1.0 * sc)


# ---------------------------------------------------------------------------
# Panel Scenario Renderer (Syncs 1:1 with `EchoMapOverlay::composite`)
# ---------------------------------------------------------------------------
def render_viewport(
    w: int,
    h: int,
    *,
    force_sight_on: bool,
    pill_title: str,
    pill_status: Optional[str],
    pill_border: Tuple[float, float, float],
    selected_planet: int,
    dormant_nodes: List[Tuple[int, bool]],
    flashpoints: List[Dict[str, object]],
    palindrome_active: bool,
    palindrome_sensed: bool,
    tooltip: Dict[str, object],
    time_s: float,
) -> Image.Image:
    sc = w / 532.0
    buf = build_starfield_backdrop(w, h, force_sight_on)

    # Subtle Malachor V ambient Force Echo ripple on Force-Sight-ON panels (strictly subordinate)
    if force_sight_on:
        mx, my = planet_px(PLANET_MALACHOR_V, w, h)
        add_radial_halo(buf, mx, my, 24.0 * sc, (0.68, 0.28, 0.92), 0.28)
        add_thin_ring(buf, mx, my, 48.0 * sc, 2.2 * sc, (0.66, 0.28, 0.92), 0.16)
        add_thin_ring(buf, mx, my, 92.0 * sc, 2.6 * sc, (0.58, 0.26, 0.88), 0.10)

    # 1. Dormant Rings (dim faint dashed slate-indigo rings + 4 astrogation compass ticks)
    for idx, (pid, seed_waiting) in enumerate(dormant_nodes):
        cx, cy = planet_px(pid, w, h)
        rad = (14.4 if seed_waiting else 12.8) * sc
        alpha = 0.44 if seed_waiting else 0.28
        col = COL_DORMANT_SEED if seed_waiting else COL_DORMANT_DIM
        add_dashed_ring(buf, cx, cy, rad, 1.25 * sc, 10, time_s * 0.18 + idx * 0.5, col, alpha)
        tick = 2.6 * sc
        for dx, dy in ((1.0, 0.0), (-1.0, 0.0), (0.0, 1.0), (0.0, -1.0)):
            add_segment(
                buf,
                (cx + dx * (rad - 1.0), cy + dy * (rad - 1.0)),
                (cx + dx * (rad + tick), cy + dy * (rad + tick)),
                col,
                alpha * 0.95,
                1.0 * sc,
            )

    # 2. Causal Tether Arcs + Co-Located Citadel Orbital Ring
    pair_totals: Dict[Tuple[int, int], int] = {}
    for fp in flashpoints:
        a = planet_cluster(int(fp["origin"]))  # type: ignore[arg-type]
        b = planet_cluster(int(fp["target"]))  # type: ignore[arg-type]
        if a != b:
            key = (min(a, b), max(a, b))
            pair_totals[key] = pair_totals.get(key, 0) + 1
    pair_seen: Dict[Tuple[int, int], int] = {}

    for pass_active in (False, True):
        for idx, fp in enumerate(flashpoints):
            is_act = bool(fp["active"])
            if is_act != pass_active:
                continue
            orig = int(fp["origin"])  # type: ignore[arg-type]
            targ = int(fp["target"])  # type: ignore[arg-type]
            p0 = planet_px(orig, w, h)
            p1 = planet_px(targ, w, h)
            seed = idx * 1.13 + float(fp.get("seed", idx * 0.47))  # type: ignore[arg-type]
            dist = math.hypot(p1[0] - p0[0], p1[1] - p0[1])
            col = fp["rgb"]  # type: ignore[assignment]
            if dist < 10.0 * sc:
                add_tilted_orbital_ring(
                    buf,
                    p1[0],
                    p1[1],
                    24.0 * sc,
                    10.2 * sc,
                    -0.38,
                    col,  # type: ignore[arg-type]
                    0.70 if is_act else 0.40,
                    time_s,
                    seed,
                    2 if is_act else 1,
                    sc,
                )
            else:
                a = planet_cluster(orig)
                b = planet_cluster(targ)
                key = (min(a, b), max(a, b))
                total = pair_totals.get(key, 1)
                lane = pair_seen.get(key, 0)
                pair_seen[key] = lane + 1
                lane_offset = lane - (total - 1) * 0.5
                base_sign = -1.0 if orig <= targ else 1.0
                base_arch = max(16.0 * sc, min(42.0 * sc, dist * 0.21)) * base_sign
                arch = base_arch + lane_offset * 14.5 * sc
                add_causal_tether_arc(buf, p0, p1, arch, col, time_s, seed, is_act, sc)  # type: ignore[arg-type]

    # 3. Draw retail planet spheres beneath beacon crisp rings so planets stay sharp & readable
    draw_planets_layer(buf, sc, selected_planet, force_sight_on)

    # Subtle crimson Dark-Nexus ambient stir on Korriban in Apex view (subordinate to Telos Palindrome)
    if palindrome_active:
        kx, ky = planet_px(PLANET_KORRIBAN, w, h)
        add_radial_halo(buf, kx, ky, 19.0 * sc, COL_ACT_CRIMSON, 0.28)
        add_thin_ring(buf, kx, ky, 14.5 * sc, 1.1 * sc, COL_ACT_CRIMSON, 0.36)

    # 4. Sensed & Active Beacons
    lit_clusters: Dict[int, Dict[str, object]] = {}
    for fp in flashpoints:
        cl = planet_cluster(int(fp["target"]))  # type: ignore[arg-type]
        is_act = bool(fp["active"])
        prev = lit_clusters.get(cl)
        if prev is None or (is_act and not bool(prev["active"])):
            lit_clusters[cl] = {"active": is_act, "rgb": fp["rgb"]}

    for cl, info in lit_clusters.items():
        cx, cy = planet_px(cl, w, h)
        pulse = 0.5 + 0.5 * math.sin(time_s * 3.2 + cl * 0.91)
        if not bool(info["active"]):
            # Sensed: pulsing luminous solar-gold core + outer amethyst Force Sight ring + 45-deg gold diamond
            add_radial_halo(buf, cx, cy, (16.0 + 3.2 * pulse) * sc, (1.00, 0.78, 0.22), 0.38 + 0.16 * pulse)
            add_thin_ring(buf, cx, cy, (14.8 + 2.8 * pulse) * sc, 1.35 * sc, COL_SENSED_AMETHYST, 0.50 + 0.20 * pulse)
            add_diamond_beacon(buf, cx, cy, (10.5 + 1.6 * pulse) * sc, 1.3 * sc, (1.00, 0.80, 0.24), 0.66 + 0.14 * pulse)
        else:
            col = info["rgb"]  # type: ignore[assignment]
            hot = (
                min(1.0, col[0] * 0.60 + 0.40),  # type: ignore[index]
                min(1.0, col[1] * 0.60 + 0.36),  # type: ignore[index]
                min(1.0, col[2] * 0.60 + 0.24),  # type: ignore[index]
            )
            add_radial_halo(buf, cx, cy, (18.0 + 2.2 * pulse) * sc, col, 0.38)  # type: ignore[arg-type]
            add_thin_ring(buf, cx, cy, (13.4 + 1.0 * pulse) * sc, 1.25 * sc, hot, 0.66)
            add_thin_ring(buf, cx, cy, (18.4 + 2.0 * pulse) * sc, 1.10 * sc, col, 0.48)  # type: ignore[arg-type]
            add_diamond_beacon(buf, cx, cy, (11.6 + 1.0 * pulse) * sc, 1.20 * sc, hot, 0.68)
            add_star_flare(buf, cx, cy, (17.5 + 3.2 * pulse) * sc, hot, 0.46, sc)

    # 5. Apex RES_PALINDROME Convergence Crown (or faint pre-convergence dashed halo when Sensed)
    tx, ty = planet_px(PLANET_TELOS, w, h)
    if palindrome_active:
        add_palindrome_convergence(buf, tx, ty, sc, time_s)
    elif palindrome_sensed:
        add_dashed_ring(buf, tx, ty, 26.0 * sc, 1.3 * sc, 16, -time_s * 0.45, (0.94, 0.74, 0.42), 0.46)

    # Convert float HDR-clamped buffer to u8 RGB for crisp bitmap HUD & planet labels
    img_u8 = np.clip(buf * 255.0, 0.0, 255.0).astype(np.uint8)

    # Subtle planet labels (positioned cleanly with zero overlap on beacons/tooltip)
    for pid, spec in PLANET_SPECS.items():
        cx, cy = planet_px(pid, w, h)
        ox, oy = spec["label_off"]  # type: ignore[misc]
        lx = max(4, min(w - 90, int(cx + ox * sc)))
        ly = max(4, min(h - 12, int(cy + oy * sc)))
        # Keep labels clear of top-left pill and bottom-right tooltip
        if ly < int(36 * sc) and lx < int(275 * sc):
            continue
        col_txt = (196, 214, 232) if pid != selected_planet else (250, 244, 214)
        draw_text_5x7_arr(img_u8, lx + 1, ly + 1, str(spec["name"]), (6, 10, 18), scale=1)
        draw_text_5x7_arr(img_u8, lx, ly, str(spec["name"]), col_txt, scale=1)

    # 6. Top-Left Force Sight Pill (matching `FORCE_SIGHT_PILL_ON/OFF` proportional geometry)
    px = int(8 * sc)
    py = int(7 * sc)
    vp_pil = Image.fromarray(img_u8, mode="RGB")
    vp_draw = ImageDraw.Draw(vp_pil)
    f_pill_hdr = load_ui_font(14, bold=True)
    f_pill_sub = load_ui_font(12, bold=False)

    if pill_status is not None:
        pw = max(
            int(vp_draw.textlength(pill_title, font=f_pill_hdr)),
            int(vp_draw.textlength(pill_status, font=f_pill_sub)),
        ) + 22
        ph = 42
    else:
        pw = int(vp_draw.textlength(pill_title, font=f_pill_hdr)) + 22
        ph = 24
    # Alpha-blend translucent pill backdrop
    bg_pill = np.array([12, 10, 26], dtype=np.float32)
    img_u8[py : py + ph, px : px + pw] = (
        img_u8[py : py + ph, px : px + pw] * 0.22 + bg_pill * 0.78
    ).astype(np.uint8)
    pb_u8 = tuple(int(min(255, c * 255)) for c in pill_border)
    img_u8[py, px : px + pw] = pb_u8
    img_u8[py + ph - 1, px : px + pw] = pb_u8
    img_u8[py : py + ph, px] = pb_u8
    img_u8[py : py + ph, px + pw - 1] = pb_u8

    # 7. Crisp KOTOR II Pure-ASCII Resonance Tooltip / Detail Panel (strictly <= 28.5% viewport width
    #    matching echo_map.rs 154/532 = 28.9%, staying >= 38px CLEAR right of Nar Shaddaa!)
    title_lines: List[str] = list(tooltip["title_lines"])  # type: ignore[arg-type]
    f_tip_hdr = load_ui_font(14, bold=True)
    f_tip_txt = load_ui_font(13, bold=False)
    box_w = min(252, int(w * 0.278))
    line_h = 17
    pad_x = 11
    pad_y = 8
    hdr_h = 22
    total_rows = len(title_lines) + 4
    box_h = pad_y * 2 + hdr_h + total_rows * line_h + 12
    bx = w - box_w - 8
    by = h - box_h - 8

    # Translucent dark slate-indigo card backdrop + subtle header band
    panel_bg = np.array([8, 12, 24], dtype=np.float32)
    img_u8[by : by + box_h, bx : bx + box_w] = (
        img_u8[by : by + box_h, bx : bx + box_w] * 0.12 + panel_bg * 0.88
    ).astype(np.uint8)
    hdr_bg = np.array([18, 24, 46], dtype=np.float32)
    img_u8[by + 1 : by + 1 + hdr_h, bx + 1 : bx + box_w - 1] = (
        img_u8[by + 1 : by + 1 + hdr_h, bx + 1 : bx + box_w - 1] * 0.22 + hdr_bg * 0.78
    ).astype(np.uint8)

    acc = tooltip["accent_rgb"]  # type: ignore[assignment]
    acc_u8 = tuple(int(min(255, c * 220)) for c in acc)  # type: ignore[union-attr]
    img_u8[by, bx : bx + box_w] = acc_u8
    img_u8[by + box_h - 1, bx : bx + box_w] = acc_u8
    img_u8[by : by + box_h, bx] = acc_u8
    img_u8[by : by + box_h, bx + box_w - 1] = acc_u8
    img_u8[by + 1 : by + 3, bx + 1 : bx + box_w - 1] = tuple(int(min(255, c * 245)) for c in acc)  # type: ignore[union-attr]

    # KOTOR II corner L-brackets
    tick = 8
    crn = (242, 236, 214)
    img_u8[by, bx : bx + tick] = crn
    img_u8[by : by + tick, bx] = crn
    img_u8[by, bx + box_w - tick : bx + box_w] = crn
    img_u8[by : by + tick, bx + box_w - 1] = crn
    img_u8[by + box_h - 1, bx : bx + tick] = crn
    img_u8[by + box_h - tick : by + box_h, bx] = crn
    img_u8[by + box_h - 1, bx + box_w - tick : bx + box_w] = crn
    img_u8[by + box_h - tick : by + box_h, bx + box_w - 1] = crn

    div_y = by + pad_y + hdr_h + (len(title_lines) + 3) * line_h + 4
    img_u8[div_y : div_y + 1, bx + pad_x : bx + box_w - pad_x] = tuple(int(c * 155) for c in acc)  # type: ignore[union-attr]

    vp_pil = Image.fromarray(img_u8, mode="RGB")
    vp_draw = ImageDraw.Draw(vp_pil)
    vp_draw.text((px + 10, py + 4), pill_title, font=f_pill_hdr, fill=(236, 212, 255))
    if pill_status is not None:
        vp_draw.text((px + 10, py + 23), pill_status, font=f_pill_sub, fill=(244, 232, 255))

    tx_p = bx + pad_x
    ty_p = by + 5
    hdr_col = tuple(int(min(255, (c * 0.65 + 0.35) * 255)) for c in acc)  # type: ignore[union-attr]
    vp_draw.text((tx_p, ty_p), str(tooltip["header"]), font=f_tip_hdr, fill=hdr_col)
    ty_p = by + pad_y + hdr_h
    for line in title_lines:
        vp_draw.text((tx_p, ty_p), line, font=f_tip_hdr, fill=(244, 240, 224))
        ty_p += line_h
    vp_draw.text((tx_p, ty_p), str(tooltip["source"]), font=f_tip_txt, fill=(158, 214, 238))
    ty_p += line_h
    vp_draw.text((tx_p, ty_p), str(tooltip["route"]), font=f_tip_txt, fill=(246, 214, 128))
    ty_p += line_h
    vp_draw.text((tx_p, ty_p), str(tooltip["ripple"]), font=f_tip_txt, fill=(202, 212, 230))
    goto_col = tooltip["goto_rgb"]  # type: ignore[assignment]
    vp_draw.text((tx_p, div_y + 5), str(tooltip["goto"]), font=f_tip_hdr, fill=goto_col)  # type: ignore[arg-type]

    return vp_pil


def build_contact_sheet(out_path: Path) -> None:
    W, H = 1920, 1080
    sheet = Image.new("RGB", (W, H), (7, 10, 18))
    draw = ImageDraw.Draw(sheet)

    f_banner = load_ui_font(20, bold=True)
    f_legend = load_ui_font(13, bold=False)
    f_phdr = load_ui_font(15, bold=True)
    f_pmeta = load_ui_font(12, bold=False)

    # Top Master QA Header Bar
    draw.rectangle([0, 0, W, 56], fill=(11, 16, 30))
    draw.line([(0, 56), (W, 56)], fill=(54, 118, 152), width=2)
    draw.text(
        (22, 10),
        "PROJECT REDEMPTION // ECHO GALAXY MAP: FORCE SIGHT RESONANCE FLASHPOINTS (3951 BBY)",
        font=f_banner,
        fill=(232, 238, 248),
    )
    legend_items = [
        ((118, 148, 206), "DORMANT: Faint Slate Ring"),
        ((246, 202, 86), "SENSED: Pulsing Gold/Amethyst"),
        ((118, 224, 244), "ACTIVE: Ignited Beacon + Shimmering Causal Tether"),
        ((220, 140, 250), "APEX: RES_PALINDROME Convergence"),
    ]
    lx = 22
    for lcol, ltxt in legend_items:
        draw.rectangle([lx, 38, lx + 11, 47], fill=lcol, outline=(240, 240, 240))
        draw.text((lx + 16, 35), ltxt, font=f_legend, fill=(186, 204, 224))
        lx += int(len(ltxt) * 7.6) + 40

    # Four canonical Wave 4B scenarios
    scenarios = [
        {
            "title": "PANEL 1 // PRE-FORCE-SIGHT BASELINE (DORMANT)",
            "badge": "FORCE SIGHT: NONE  |  G0-T0: LOCKED",
            "badge_col": (150, 168, 198),
            "footer": "resonance_map_flashpoints()=[] | Dormant slate rings on Telos, Nar Shaddaa, Onderon, Dxun, Dantooine | Zero spoilers",
            "kwargs": dict(
                force_sight_on=False,
                pill_title="FORCE SIGHT: DORMANT",
                pill_status=None,
                pill_border=(0.42, 0.56, 0.78),
                selected_planet=PLANET_TELOS,
                dormant_nodes=[
                    (PLANET_TELOS, True),
                    (PLANET_NAR_SHADDAA, True),
                    (PLANET_ONDERON, False),
                    (PLANET_DXUN, False),
                    (PLANET_DANTOOINE, False),
                ],
                flashpoints=[],
                palindrome_active=False,
                palindrome_sensed=False,
                tooltip={
                    "header": "[DORMANT] LATENT ECHO",
                    "title_lines": ["FORCE SIGHT REQUIRED", "DORMANT ECHO THREADS"],
                    "source": "LATENT SEEDS: 2",
                    "route": "SECTOR: TELOS",
                    "ripple": "STATUS: UNAWAKENED",
                    "goto": "ECHOES: UNCHARTED",
                    "accent_rgb": (0.44, 0.58, 0.80),
                    "goto_rgb": (146, 160, 184),
                },
                time_s=1.0,
            ),
        },
        {
            "title": "PANEL 2 // EARLY FORCE SIGHT (232TEL TANK GOLEM INT>=16) -- SENSED",
            "badge": "PR_TEL_GOLEM_FSIGHT=1 (NO VISAS)  |  G0-T0: LOCKED",
            "badge_col": (248, 206, 94),
            "footer": "Early Force Sight (INT>=16): Sensed gold/amethyst beacons & preview arcs ignite; pre-G0-T0 nodes stay spoiler-free",
            "kwargs": dict(
                force_sight_on=True,
                pill_title="[F] EARLY FORCE SIGHT: ON",
                pill_status="ECHOES: 1 | RES: 0 ACT 3 SNS",
                pill_border=(0.96, 0.78, 0.34),
                selected_planet=PLANET_CITADEL,
                dormant_nodes=[
                    (PLANET_DXUN, False),
                ],
                flashpoints=[
                    {
                        "origin": PLANET_NAR_SHADDAA,
                        "target": PLANET_CITADEL,
                        "active": False,
                        "rgb": COL_SENSED_GOLD,
                        "seed": 0.4,
                    },
                    {
                        "origin": PLANET_ONDERON,
                        "target": PLANET_CITADEL,
                        "active": False,
                        "rgb": COL_SENSED_GOLD,
                        "seed": 1.3,
                    },
                    {
                        "origin": PLANET_DANTOOINE,
                        "target": PLANET_CITADEL,
                        "active": False,
                        "rgb": COL_SENSED_GOLD,
                        "seed": 2.2,
                    },
                    {
                        "origin": PLANET_CITADEL,
                        "target": PLANET_NAR_SHADDAA,
                        "active": False,
                        "rgb": COL_SENSED_GOLD,
                        "seed": 3.1,
                    },
                ],
                palindrome_active=False,
                palindrome_sensed=False,
                tooltip={
                    "header": "[SENSED] COVERT THREAD",
                    "title_lines": ["DISPLACED TIDE"],
                    "source": "SRC: DISPLACED TIDE",
                    "route": "NAR SHADDAA -> CITADEL",
                    "ripple": "GATE: SHADOW BROKER",
                    "goto": "SHADOW NET: LOCKED",
                    "accent_rgb": (0.96, 0.78, 0.34),
                    "goto_rgb": (146, 160, 184),
                },
                time_s=0.75,
            ),
        },
        {
            "title": "PANEL 3 // MIDGAME ACTIVE CAUSAL TETHER ARCS + TOOLTIP",
            "badge": "ACTIVE: 5  SENSED: 1  |  G0-T0: ACTIVE (+18, 2/6)",
            "badge_col": (118, 226, 238),
            "footer": "Active cascades ignite shimmering Bezier tethers + Citadel Orbital Ring + directional pulses; Palindrome telegraphed",
            "kwargs": dict(
                force_sight_on=True,
                pill_title="[F] FORCE SIGHT: ON",
                pill_status="ECHOES: 1 | RES: 5 ACT 1 SNS",
                pill_border=(0.46, 0.88, 0.96),
                selected_planet=PLANET_NAR_SHADDAA,
                dormant_nodes=[
                    (PLANET_DANTOOINE, False),
                ],
                flashpoints=[
                    {
                        "origin": PLANET_CITADEL,
                        "target": PLANET_NAR_SHADDAA,
                        "active": True,
                        "rgb": COL_ACT_AMETHYST,
                        "seed": 0.5,
                    },
                    {
                        "origin": PLANET_NAR_SHADDAA,
                        "target": PLANET_CITADEL,
                        "active": True,
                        "rgb": COL_ACT_CYAN,
                        "seed": 1.6,
                    },
                    {
                        "origin": PLANET_CITADEL,
                        "target": PLANET_ONDERON,
                        "active": True,
                        "rgb": COL_ACT_CYAN,
                        "seed": 2.4,
                    },
                    {
                        "origin": PLANET_TELOS,
                        "target": PLANET_CITADEL,
                        "active": True,
                        "rgb": COL_ACT_AMETHYST,
                        "seed": 3.2,
                    },
                    {
                        "origin": PLANET_DXUN,
                        "target": PLANET_CITADEL,
                        "active": True,
                        "rgb": COL_ACT_AMETHYST,
                        "seed": 4.1,
                    },
                ],
                palindrome_active=False,
                palindrome_sensed=True,
                tooltip={
                    "header": "[ACTIVE] SYNDICATE ECHO",
                    "title_lines": ["TELOS-NAR SHADDAA", "EXCHANGE CONDUIT"],
                    "source": "SRC: SYNDICATE FAULT",
                    "route": "CITADEL -> NAR SHADDAA",
                    "ripple": "RIPPLE: DOCK HANDLER",
                    "goto": "G0-T0: ACTIVE +18 (2/6)",
                    "accent_rgb": (0.88, 0.54, 0.98),
                    "goto_rgb": (124, 224, 232),
                },
                time_s=1.35,
            ),
        },
        {
            "title": "PANEL 4 // APEX RES_PALINDROME CONVERGENCE OVER TELOS",
            "badge": "APEX ACTIVE  |  G0-T0: ASCENDANT (+38, 6/6)",
            "badge_col": (246, 206, 118),
            "footer": "Outer Rim fault lines knot over Telos: dual armillary Palindrome crown + Peragus->Telos apex prime Ravager sabotage",
            "kwargs": dict(
                force_sight_on=True,
                pill_title="[F] FORCE SIGHT: ON",
                pill_status="PALINDROME APEX | RES: 9A 0S",
                pill_border=(0.94, 0.76, 0.38),
                selected_planet=PLANET_TELOS,
                dormant_nodes=[],
                flashpoints=[
                    {
                        "origin": PLANET_CITADEL,
                        "target": PLANET_NAR_SHADDAA,
                        "active": True,
                        "rgb": COL_ACT_AMETHYST,
                        "seed": 0.3,
                    },
                    {
                        "origin": PLANET_NAR_SHADDAA,
                        "target": PLANET_CITADEL,
                        "active": True,
                        "rgb": COL_ACT_CYAN,
                        "seed": 1.1,
                    },
                    {
                        "origin": PLANET_CITADEL,
                        "target": PLANET_ONDERON,
                        "active": True,
                        "rgb": COL_ACT_CYAN,
                        "seed": 2.0,
                    },
                    {
                        "origin": PLANET_ONDERON,
                        "target": PLANET_CITADEL,
                        "active": True,
                        "rgb": COL_ACT_CYAN,
                        "seed": 2.8,
                    },
                    {
                        "origin": PLANET_DXUN,
                        "target": PLANET_CITADEL,
                        "active": True,
                        "rgb": COL_ACT_AMETHYST,
                        "seed": 3.5,
                    },
                    {
                        "origin": PLANET_DANTOOINE,
                        "target": PLANET_CITADEL,
                        "active": True,
                        "rgb": COL_ACT_CYAN,
                        "seed": 4.2,
                    },
                    {
                        "origin": PLANET_TELOS,
                        "target": PLANET_CITADEL,
                        "active": True,
                        "rgb": COL_PAL_GOLD,
                        "seed": 4.9,
                    },
                    {
                        "origin": PLANET_PERAGUS,
                        "target": PLANET_TELOS,
                        "active": True,
                        "rgb": COL_PAL_AMETHYST,
                        "seed": 5.7,
                    },
                ],
                palindrome_active=True,
                palindrome_sensed=False,
                tooltip={
                    "header": "[APEX] TELOS PALINDROME",
                    "title_lines": ["SHADOW HAND OVER TELOS", "(THE PALINDROME)"],
                    "source": "SRC: MACHINE ECHO",
                    "route": "PERAGUS -> TELOS APEX",
                    "ripple": "RIPPLE: RAVAGER SABOTAGE",
                    "goto": "G0-T0: ASCENDANT +38 6/6",
                    "accent_rgb": (0.92, 0.72, 0.34),
                    "goto_rgb": (246, 206, 118),
                },
                time_s=1.85,
            ),
        },
    ]

    pad_outer = 18
    gutter_x = 16
    gutter_y = 14
    top_y = 68
    cell_w = (W - pad_outer * 2 - gutter_x) // 2  # 934
    cell_h = (H - top_y - pad_outer - gutter_y) // 2  # 490
    vp_w = cell_w - 16  # 918
    vp_h = 370  # exact ~2.48:1 aspect matching retail 532x214

    for idx, sc_cfg in enumerate(scenarios):
        col = idx % 2
        row = idx // 2
        x0 = pad_outer + col * (cell_w + gutter_x)
        y0 = top_y + row * (cell_h + gutter_y)

        # Panel frame
        draw.rectangle([x0, y0, x0 + cell_w, y0 + cell_h], fill=(12, 16, 28), outline=(44, 78, 108), width=2)
        draw.rectangle([x0 + 2, y0 + 2, x0 + cell_w - 2, y0 + 34], fill=(18, 24, 42))
        draw.text((x0 + 12, y0 + 9), str(sc_cfg["title"]), font=f_phdr, fill=(236, 242, 250))

        badge = str(sc_cfg["badge"])
        b_col = sc_cfg["badge_col"]
        bw = int(len(badge) * 7.2) + 16
        draw.rectangle(
            [x0 + cell_w - bw - 10, y0 + 7, x0 + cell_w - 10, y0 + 29],
            fill=(10, 14, 24),
            outline=b_col,  # type: ignore[arg-type]
            width=1,
        )
        draw.text((x0 + cell_w - bw - 2, y0 + 11), badge, font=f_pmeta, fill=b_col)  # type: ignore[arg-type]

        # Render exact 3D_PlanetDisplay viewport
        vp_img = render_viewport(vp_w, vp_h, **sc_cfg["kwargs"])  # type: ignore[arg-type]
        vx = x0 + 8
        vy = y0 + 40
        sheet.paste(vp_img, (vx, vy))
        draw.rectangle([vx - 1, vy - 1, vx + vp_w, vy + vp_h], outline=(62, 108, 142), width=1)

        # Footer telemetry summary bar
        fy = vy + vp_h + 10
        draw.rectangle([x0 + 8, fy, x0 + cell_w - 8, y0 + cell_h - 8], fill=(9, 13, 24), outline=(34, 58, 82), width=1)
        draw.text((x0 + 16, fy + 24), str(sc_cfg["footer"]), font=f_pmeta, fill=(176, 198, 220))
        draw.text(
            (x0 + 16, fy + 6),
            "LIVE WIRE: tsl_sim::resonance_cascades::resonance_map_flashpoints -> echo_map::EchoMapOverlay::composite",
            font=f_pmeta,
            fill=(116, 186, 214),
        )

    out_path.parent.mkdir(parents=True, exist_ok=True)
    sheet.save(out_path, format="PNG")
    print(f"[OK] Saved 1920x1080 4-panel Echo Resonance QA sheet: {out_path}")


def build_rust_dump_sheet(rust_dir: Path, out_path: Path) -> None:
    """Optional verification helper: stitches raw Rust-composited 532x214 PNGs into a 2x2 sheet."""
    names = [
        ("rust_p1_dormant.png", "RUST LIVE 1: PRE-FORCE-SIGHT (DORMANT)"),
        ("rust_p2_early_sensed.png", "RUST LIVE 2: EARLY FORCE SIGHT (SENSED)"),
        ("rust_p3_midgame_active.png", "RUST LIVE 3: MIDGAME ACTIVE TETHERS"),
        ("rust_p4_palindrome.png", "RUST LIVE 4: APEX RES_PALINDROME"),
    ]
    imgs = []
    for fn, label in names:
        p = rust_dir / fn
        if not p.is_file():
            raise FileNotFoundError(f"Missing Rust dump frame: {p}")
        imgs.append((Image.open(p).convert("RGB"), label))
    fw, fh = imgs[0][0].size
    scale = 2
    cw, ch = fw * scale, fh * scale
    sheet = Image.new("RGB", (cw * 2 + 48, ch * 2 + 120), (8, 10, 18))
    draw = ImageDraw.Draw(sheet)
    f_hdr = load_ui_font(16, bold=True)
    for idx, (im, lbl) in enumerate(imgs):
        c, r = idx % 2, idx // 2
        x = 16 + c * (cw + 16)
        y = 16 + r * (ch + 44)
        draw.text((x, y), lbl, font=f_hdr, fill=(224, 236, 250))
        sheet.paste(im.resize((cw, ch), Image.Resampling.NEAREST), (x, y + 24))
    out_path.parent.mkdir(parents=True, exist_ok=True)
    sheet.save(out_path, format="PNG")
    print(f"[OK] Saved Rust raw composite verification sheet: {out_path}")


def main() -> None:
    ap = argparse.ArgumentParser(
        description="Render 1920x1080 4-panel Echo Galaxy Map Force Sight Resonance QA contact sheet."
    )
    ap.add_argument(
        "--out",
        type=Path,
        default=Path("echo_resonance_qa_4panel.png"),
        help="Output PNG path for the 1920x1080 4-panel QA contact sheet.",
    )
    ap.add_argument(
        "--rust-dir",
        type=Path,
        default=None,
        help="Optional directory containing raw Rust EchoMapOverlay::composite PNG dumps to stitch.",
    )
    ap.add_argument(
        "--rust-out",
        type=Path,
        default=None,
        help="Output PNG path when --rust-dir is provided.",
    )
    args = ap.parse_args()
    build_contact_sheet(args.out)
    if args.rust_dir is not None:
        rust_out = args.rust_out or args.out.with_name(args.out.stem + "_rust_raw.png")
        build_rust_dump_sheet(args.rust_dir, rust_out)


if __name__ == "__main__":
    main()
