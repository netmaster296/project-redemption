#!/usr/bin/env python3
"""
Build Project Redemption's 3 unique, sculpted high-resolution Alignment Gain icons:
  - pr_align_light.{png,tga}   (Blue)   : Jedi Ascending Winged Starburst Crest
  - pr_align_dark.{png,tga}    (Red)    : Sith Jagged Fang-Crown & Fractured Crimson Rift
  - pr_align_purple.{png,tga}  (Purple) : Undivided Blade-Pierced Eclipse Fulcrum

Rendered via 1024x1024 analytical 2D SDFs + chiseled pitched-roof 3D bevel heightfields +
high-contrast directional metallic PBR shading + recessed plasma energy channels ->
4x Lanczos supersampled to razor-sharp 256x256 RGBA PNG and uncompressed 32-bit BGRA TGA
(matching KOTOR II's bottom-left origin `img_type=2, bpp=32, desc=0x08` convention).

Zero flat circles, zero recolored clones, zero clipped edges -- unmistakably distinct
silhouettes at both 32px HUD toast scale and 256px macro!
"""

from __future__ import annotations

import argparse
import math
import os
import struct
from pathlib import Path
from typing import Callable

import numpy as np
from PIL import Image, ImageDraw, ImageFont

RENDER_DIM = 1024
OUT_DIM = 256


# ---------------------------------------------------------------------------
# Analytical 2D SDF Primitives (coordinate space: x right [-1, 1], y UP [-1, 1])
# ---------------------------------------------------------------------------

def make_grid(dim: int) -> tuple[np.ndarray, np.ndarray]:
    lin = np.linspace(-1.0, 1.0, dim, dtype=np.float32)
    x, y_down = np.meshgrid(lin, lin)
    y = -y_down  # +y is UP
    return x, y


def smoothstep(edge0: float, edge1: float, x: np.ndarray | float) -> np.ndarray:
    t = np.clip((x - edge0) / (edge1 - edge0), 0.0, 1.0)
    return t * t * (3.0 - 2.0 * t)


def smin(a: np.ndarray, b: np.ndarray, k: float) -> np.ndarray:
    h = np.maximum(k - np.abs(a - b), 0.0) / k
    return np.minimum(a, b) - h * h * k * 0.25


def smax(a: np.ndarray, b: np.ndarray, k: float) -> np.ndarray:
    return -smin(-a, -b, k)


def sd_segment(
    x: np.ndarray,
    y: np.ndarray,
    ax: float,
    ay: float,
    bx: float,
    by: float,
) -> tuple[np.ndarray, np.ndarray]:
    pax = x - ax
    pay = y - ay
    bax = bx - ax
    bay = by - ay
    denom = max(bax * bax + bay * bay, 1e-12)
    t = np.clip((pax * bax + pay * bay) / denom, 0.0, 1.0)
    d = np.hypot(pax - bax * t, pay - bay * t)
    return d, t


def sd_tapered_curve(
    x: np.ndarray,
    y: np.ndarray,
    pts: list[tuple[float, float, float]],
    substeps: int = 10,
) -> np.ndarray:
    """Smooth Catmull-Rom ribbon with per-vertex half-width radius `(px, py, radius)`."""
    dense: list[tuple[float, float, float]] = []
    n = len(pts)
    for i in range(n - 1):
        p0 = pts[max(i - 1, 0)]
        p1 = pts[i]
        p2 = pts[i + 1]
        p3 = pts[min(i + 2, n - 1)]
        for s in range(substeps):
            t = s / float(substeps)
            t2 = t * t
            t3 = t2 * t
            px = 0.5 * (
                (2.0 * p1[0])
                + (-p0[0] + p2[0]) * t
                + (2.0 * p0[0] - 5.0 * p1[0] + 4.0 * p2[0] - p3[0]) * t2
                + (-p0[0] + 3.0 * p1[0] - 3.0 * p2[0] + p3[0]) * t3
            )
            py = 0.5 * (
                (2.0 * p1[1])
                + (-p0[1] + p2[1]) * t
                + (2.0 * p0[1] - 5.0 * p1[1] + 4.0 * p2[1] - p3[1]) * t2
                + (-p0[1] + 3.0 * p1[1] - 3.0 * p2[1] + p3[1]) * t3
            )
            pr = p1[2] * (1.0 - t) + p2[2] * t
            dense.append((px, py, pr))
    dense.append(pts[-1])

    best = np.full_like(x, 1e6, dtype=np.float32)
    for i in range(len(dense) - 1):
        ax, ay, ar = dense[i]
        bx, by, br = dense[i + 1]
        d, t = sd_segment(x, y, ax, ay, bx, by)
        rad = ar + (br - ar) * t
        best = np.minimum(best, d - rad)
    return best


def sd_polygon(x: np.ndarray, y: np.ndarray, verts: list[tuple[float, float]]) -> np.ndarray:
    """Exact analytical signed distance to a simple closed polygon (CCW or CW)."""
    n = len(verts)
    d2 = np.full_like(x, 1e9, dtype=np.float32)
    sign = np.ones_like(x, dtype=np.float32)
    for i in range(n):
        ax, ay = verts[i]
        bx, by = verts[(i + 1) % n]
        ex = bx - ax
        ey = by - ay
        wx = x - ax
        wy = y - ay
        denom = max(ex * ex + ey * ey, 1e-12)
        t = np.clip((wx * ex + wy * ey) / denom, 0.0, 1.0)
        dx = wx - ex * t
        dy = wy - ey * t
        d2 = np.minimum(d2, dx * dx + dy * dy)
        c1 = y >= ay
        c2 = y < by
        c3 = ex * wy > ey * wx
        cond = (c1 & c2 & c3) | ((~c1) & (~c2) & (~c3))
        sign = np.where(cond, -sign, sign)
    return sign * np.sqrt(d2)


def sd_star4(
    x: np.ndarray,
    y: np.ndarray,
    rx: float,
    ry_up: float,
    ry_dn: float,
    waist: float,
) -> np.ndarray:
    verts = [
        (0.0, ry_up),
        (waist, waist * 0.90),
        (rx, 0.0),
        (waist, -waist * 0.90),
        (0.0, -ry_dn),
        (-waist, -waist * 0.90),
        (-rx, 0.0),
        (-waist, waist * 0.90),
    ]
    return sd_polygon(x, y, verts)


def sd_diamond(x: np.ndarray, y: np.ndarray, cx: float, cy: float, rx: float, ry: float) -> np.ndarray:
    verts = [
        (cx, cy + ry),
        (cx + rx, cy),
        (cx, cy - ry),
        (cx - rx, cy),
    ]
    return sd_polygon(x, y, verts)


def sd_arc_crescent(
    x: np.ndarray,
    y: np.ndarray,
    r_mid: float,
    half_angle_rad: float,
    center_angle_rad: float,
    max_half_width: float,
    tip_sharpness: float = 0.72,
) -> np.ndarray:
    """Smooth tapered crescent arc along circle radius `r_mid`, razor-tapered at tips."""
    ca = math.cos(-center_angle_rad)
    sa = math.sin(-center_angle_rad)
    rx = x * ca - y * sa
    ry = x * sa + y * ca

    ang = np.arctan2(ry, rx)
    ang_clamped = np.clip(ang, -half_angle_rad, half_angle_rad)
    px = r_mid * np.cos(ang_clamped)
    py = r_mid * np.sin(ang_clamped)
    d_center = np.hypot(rx - px, ry - py)

    u = np.abs(ang_clamped) / max(half_angle_rad, 1e-6)
    profile = np.power(np.clip(1.0 - u * u, 0.0, 1.0), tip_sharpness)
    w = max_half_width * profile
    return d_center - w


# ---------------------------------------------------------------------------
# Chiseled Pitched-Roof Metallic PBR + Luminous Energy Compositor
# ---------------------------------------------------------------------------

def edge_safety_mask(x: np.ndarray, y: np.ndarray, inner: float = 0.85, outer: float = 0.96) -> np.ndarray:
    """Guarantees alpha drops cleanly to 0.0 before canvas edges (zero clipped halos!)."""
    r = np.hypot(x, y)
    box_r = np.maximum(np.abs(x), np.abs(y))
    d = np.maximum(r * 0.95, box_r)
    return 1.0 - smoothstep(inner, outer, d)


def alpha_over(
    dst_rgb: np.ndarray,
    dst_a: np.ndarray,
    src_rgb: np.ndarray,
    src_a: np.ndarray,
) -> tuple[np.ndarray, np.ndarray]:
    sa = np.clip(src_a, 0.0, 1.0)[..., None]
    da = np.clip(dst_a, 0.0, 1.0)[..., None]
    out_a = sa + da * (1.0 - sa)
    out_rgb = (src_rgb * sa + dst_rgb * da * (1.0 - sa)) / np.maximum(out_a, 1e-6)
    return out_rgb, out_a[..., 0]


def add_glow(
    dst_rgb: np.ndarray,
    dst_a: np.ndarray,
    glow_rgb: np.ndarray,
    intensity: np.ndarray,
    alpha_weight: float = 0.80,
) -> tuple[np.ndarray, np.ndarray]:
    g = np.clip(intensity, 0.0, 4.0)[..., None]
    da = np.clip(dst_a, 0.0, 1.0)[..., None]
    premul_dst = dst_rgb * da
    premul_out = premul_dst + glow_rgb * g
    glow_luma = np.max(glow_rgb * g, axis=-1)
    add_a = np.clip(glow_luma * alpha_weight, 0.0, 1.0)
    out_a = 1.0 - (1.0 - dst_a) * (1.0 - add_a)
    out_rgb = premul_out / np.maximum(out_a[..., None], 1e-6)
    return out_rgb, out_a


def shade_chiseled_metal(
    x: np.ndarray,
    y: np.ndarray,
    sdf: np.ndarray,
    *,
    base_dark: tuple[float, float, float],
    base_mid: tuple[float, float, float],
    base_hi: tuple[float, float, float],
    spec_col: tuple[float, float, float],
    rim_col: tuple[float, float, float],
    bounce_col: tuple[float, float, float],
    bounce_center: tuple[float, float] = (0.0, 0.0),
    bounce_strength: float = 0.35,
    bevel_width: float = 0.14,
    slope_strength: float = 1.35,
    spec_power: float = 34.0,
    spec_intensity: float = 0.85,
    grain_scale: float = 0.035,
    rim_glint: float = 0.48,
    ridge_glint_strength: float = 0.32,
) -> tuple[np.ndarray, np.ndarray]:
    """
    True chiseled pitched-roof 3D metallic bevel shader:
    - Linearly pitched bevel ramp `h = min(-sdf, bevel_width) / bevel_width` so opposite sides
      of every wing feather, fang blade, and crescent ring carry bold ~45-degree opposing normals!
    - Produces crisp forged-metal light-vs-shadow facet splits across every medial spine
      (never washed-out pastel!) with sharp specular glints along chamfer ridges.
    """
    dim = sdf.shape[0]
    aa = 2.0 / float(dim)
    cov = 1.0 - smoothstep(-aa, aa, sdf)

    # True linear pitched-roof bevel all the way to the medial ridge!
    inside = np.maximum(-sdf, 0.0)
    u = np.clip(inside / max(bevel_width, 1e-4), 0.0, 1.0)
    # Slight smooth peak rounding over last 8% so the ridge catches a tight crisp specular line
    h = u - 0.06 * (u ** 4)

    # Exact spatial gradient in world [-1, 1] units (pixel step = 2 / dim)
    pix = 2.0 / float(dim)
    dy_down, dx_right = np.gradient(h)
    gx = (dx_right / pix) * bevel_width
    gy = -(dy_down / pix) * bevel_width  # +y is UP

    nx = -gx * slope_strength
    ny = -gy * slope_strength
    nz = np.ones_like(nx, dtype=np.float32) * 0.82
    n_len = np.sqrt(nx * nx + ny * ny + nz * nz) + 1e-6
    nx /= n_len
    ny /= n_len
    nz /= n_len

    # Subtle anisotropic brushed-metal micro-grain
    grain = (
        np.sin((x * 185.0 + y * 105.0) + 1.4 * np.sin(y * 28.0 - x * 21.0)) * 0.55
        + np.sin((x * 340.0 - y * 160.0)) * 0.30
    ) * grain_scale

    # Key directional light (top-left front) -> stark light/shadow split across medial spines!
    l1x, l1y, l1z = -0.62, 0.68, 0.39
    ndotl1 = np.clip(nx * l1x + ny * l1y + nz * l1z, 0.0, 1.0)
    h1x, h1y, h1z = l1x, l1y, l1z + 1.0
    h1l = math.sqrt(h1x * h1x + h1y * h1y + h1z * h1z)
    ndoth1 = np.clip((nx * h1x + ny * h1y + nz * h1z) / h1l, 0.0, 1.0)
    spec1 = np.power(ndoth1, spec_power) * spec_intensity

    # Colored kicker / rim light (bottom-right) so shadowed facets still show sculpted depth
    l2x, l2y, l2z = 0.72, -0.54, 0.43
    ndotl2 = np.clip(nx * l2x + ny * l2y + nz * l2z, 0.0, 1.0)
    h2x, h2y, h2z = l2x, l2y, l2z + 1.0
    h2l = math.sqrt(h2x * h2x + h2y * h2y + h2z * h2z)
    ndoth2 = np.clip((nx * h2x + ny * h2y + nz * h2z) / h2l, 0.0, 1.0)
    spec2 = np.power(ndoth2, spec_power * 0.65) * (spec_intensity * 0.48)

    # Anodized metallic horizon reflection (sharp dark-light metallic S-curve!)
    refl = ny * 0.75 - nx * 0.45 + y * 0.18 + grain
    env_band = (
        0.55 * np.exp(-((refl - 0.55) / 0.22) ** 2)
        + 0.24 * np.exp(-((refl + 0.58) / 0.26) ** 2)
    )

    # Core plasma bounce illumination onto inward-facing bevels
    bx = bounce_center[0] - x
    by = bounce_center[1] - y
    bdist = np.hypot(bx, by) + 1e-4
    bdirx = bx / bdist
    bdiry = by / bdist
    b_att = np.exp(-bdist * 2.15)
    b_face = np.clip(nx * bdirx + ny * bdiry + nz * 0.22, 0.0, 1.0)
    bounce = b_att * (0.18 + 0.95 * b_face) * bounce_strength

    # High-contrast metallic tone curve (keeps shadowed half genuinely dark & sculpted!)
    tone = np.clip(0.06 + 0.72 * ndotl1 + 0.26 * env_band + grain, 0.0, 1.0)
    c_dark = np.array(base_dark, dtype=np.float32)
    c_mid = np.array(base_mid, dtype=np.float32)
    c_hi = np.array(base_hi, dtype=np.float32)
    c_spec = np.array(spec_col, dtype=np.float32)
    c_rim = np.array(rim_col, dtype=np.float32)
    c_bnc = np.array(bounce_col, dtype=np.float32)

    low_t = smoothstep(0.04, 0.56, tone)[..., None]
    hi_t = smoothstep(0.54, 0.98, tone)[..., None]
    col = c_dark * (1.0 - low_t) + c_mid * low_t
    col = col * (1.0 - hi_t) + c_hi * hi_t

    # Crisp thin metallic edge catchlight right inside the silhouette border
    edge_glint = np.exp(-((inside - 0.006) / 0.0085) ** 2) * (0.35 + 0.65 * np.maximum(ndotl1, ndotl2))
    # Medial ridge highlight (where opposing normals meet -> gradient magnitude dips at spine!)
    grad_mag = np.hypot(gx, gy)
    medial_ridge = smoothstep(0.18, 0.72, u) * (1.0 - smoothstep(0.35, 0.92, grad_mag)) * (0.35 + 0.65 * ndotl1)

    col = (
        col
        + c_spec * (spec1[..., None] + ridge_glint_strength * medial_ridge[..., None])
        + c_rim * (spec2[..., None] + rim_glint * edge_glint[..., None] + 0.14 * ndotl2[..., None])
        + c_bnc * bounce[..., None]
    )

    # Subtle outer bevel dark rim line (1px dark frame for crisp edge contrast)
    outer_ao = smoothstep(0.0, 0.005, inside)[..., None]
    col = col * (0.62 + 0.38 * outer_ao)

    return col, cov


def linear_to_srgb_u8(rgb_lin: np.ndarray, alpha: np.ndarray) -> np.ndarray:
    """Gentle filmic shoulder preserving vivid color saturation without pastel washout."""
    c = np.maximum(rgb_lin, 0.0)
    # Luminance-preserving highlight compression keeps deep reds/blues/purples super saturated!
    luma = 0.2126 * c[..., 0] + 0.7152 * c[..., 1] + 0.0722 * c[..., 2]
    scale = (1.0 / (1.0 + 0.18 * luma))[..., None]
    c = np.clip(c * scale, 0.0, 1.0)
    srgb = np.where(c <= 0.0031308, 12.92 * c, 1.055 * np.power(np.maximum(c, 1e-7), 1.0 / 2.4) - 0.055)
    a = np.clip(alpha, 0.0, 1.0)
    out = np.zeros((*alpha.shape, 4), dtype=np.uint8)
    out[..., :3] = np.round(np.clip(srgb, 0.0, 1.0) * 255.0).astype(np.uint8)
    out[..., 3] = np.round(a * 255.0).astype(np.uint8)
    return out


# ---------------------------------------------------------------------------
# 1. BLUE - LIGHT SIDE GAIN: Jedi Ascending Winged Starburst Crest
# ---------------------------------------------------------------------------

def render_light_icon(dim: int = RENDER_DIM) -> Image.Image:
    x, y = make_grid(dim)
    ax = np.abs(x)
    env = edge_safety_mask(x, y, 0.85, 0.96)

    rgb = np.zeros((dim, dim, 3), dtype=np.float32)
    alpha = np.zeros((dim, dim), dtype=np.float32)

    # 1. Deep rich sapphire-cyan atmospheric halo behind the open winged chalice
    r_core = np.hypot(x * 0.92, (y - 0.08) * 0.95)
    halo = (
        0.58 * np.exp(-((r_core / 0.56) ** 2))
        + 0.42 * np.exp(-((r_core / 0.28) ** 2))
    ) * env
    rgb, alpha = add_glow(rgb, alpha, np.array([0.04, 0.42, 1.0], dtype=np.float32), halo, alpha_weight=0.76)

    # 2. 3-Tier Ascending Sculpted Jedi Wings (wide serene skyward V-canopy with crisp feather gaps)
    wing_outer = sd_tapered_curve(
        ax,
        y,
        [
            (0.05, -0.60, 0.042),
            (0.32, -0.46, 0.068),
            (0.62, -0.14, 0.078),
            (0.78, 0.24, 0.058),
            (0.84, 0.56, 0.011),
        ],
        substeps=12,
    )
    wing_mid = sd_tapered_curve(
        ax,
        y,
        [
            (0.11, -0.40, 0.036),
            (0.34, -0.18, 0.056),
            (0.54, 0.10, 0.052),
            (0.64, 0.38, 0.009),
        ],
        substeps=10,
    )
    wing_inner = sd_tapered_curve(
        ax,
        y,
        [
            (0.12, -0.20, 0.032),
            (0.28, 0.00, 0.044),
            (0.43, 0.21, 0.008),
        ],
        substeps=8,
    )
    cradle = sd_polygon(
        ax,
        y,
        [
            (0.0, -0.84),
            (0.16, -0.60),
            (0.30, -0.48),
            (0.22, -0.37),
            (0.08, -0.47),
            (0.0, -0.55),
        ],
    )
    wings_raw = np.minimum(np.minimum(wing_outer, wing_mid), np.minimum(wing_inner, cradle))

    # Crisp luminous cyan feather separation seams
    seam1 = sd_tapered_curve(
        ax,
        y,
        [(0.20, -0.39, 0.017), (0.48, -0.07, 0.020), (0.69, 0.27, 0.010)],
        substeps=8,
    )
    seam2 = sd_tapered_curve(
        ax,
        y,
        [(0.16, -0.21, 0.014), (0.37, 0.04, 0.016), (0.51, 0.25, 0.008)],
        substeps=8,
    )
    seams_sdf = np.minimum(seam1, seam2)
    wings_carved = smax(wings_raw, -seams_sdf, 0.005)

    # Dark navy drop-shadow under wings for razor silhouette crispness
    back_a = (1.0 - smoothstep(-0.010, 0.022, wings_raw)) * 0.78 * env
    rgb, alpha = alpha_over(rgb, alpha, np.array([0.008, 0.028, 0.085], dtype=np.float32), back_a)

    # Electric sapphire-cyan energy glowing inside feather seams!
    seam_glow = np.exp(-np.maximum(seams_sdf, 0.0) / 0.022) * (1.0 - smoothstep(-0.01, 0.04, wings_raw)) * env
    rgb, alpha = add_glow(rgb, alpha, np.array([0.10, 0.78, 1.15], dtype=np.float32), seam_glow * 1.10)

    # High-contrast chiseled celestial sapphire-silver wings (deep cobalt shadows -> crisp platinum ridges!)
    w_rgb, w_cov = shade_chiseled_metal(
        x,
        y,
        wings_carved,
        base_dark=(0.022, 0.085, 0.24),
        base_mid=(0.12, 0.36, 0.68),
        base_hi=(0.68, 0.88, 1.0),
        spec_col=(0.94, 0.99, 1.0),
        rim_col=(0.16, 0.78, 1.0),
        bounce_col=(0.12, 0.72, 1.0),
        bounce_center=(0.0, 0.10),
        bounce_strength=0.58,
        bevel_width=0.072,
        slope_strength=1.45,
        spec_power=34.0,
        spec_intensity=0.92,
        rim_glint=0.56,
        ridge_glint_strength=0.38,
    )
    rgb, alpha = alpha_over(rgb, alpha, w_rgb, w_cov * env)

    # 3. Tall Radiant 4-Point Celestial Jedi Starburst Spire (high-contrast silver-sapphire facets)
    star_outer = sd_star4(x, y - 0.09, rx=0.42, ry_up=0.77, ry_dn=0.58, waist=0.095)
    rot45_x = (x + (y - 0.09)) * 0.70710678
    rot45_y = (-x + (y - 0.09)) * 0.70710678
    star_diag = sd_star4(rot45_x, rot45_y, rx=0.25, ry_up=0.25, ry_dn=0.25, waist=0.052)
    star_sdf = np.minimum(star_outer, star_diag)

    star_sh = (1.0 - smoothstep(-0.008, 0.028, star_sdf)) * 0.70 * env
    rgb, alpha = alpha_over(rgb, alpha, np.array([0.008, 0.032, 0.10], dtype=np.float32), star_sh)

    s_rgb, s_cov = shade_chiseled_metal(
        x,
        y,
        star_sdf,
        base_dark=(0.035, 0.15, 0.42),
        base_mid=(0.20, 0.56, 0.90),
        base_hi=(0.82, 0.96, 1.0),
        spec_col=(1.0, 1.0, 1.0),
        rim_col=(0.32, 0.88, 1.0),
        bounce_col=(0.36, 0.88, 1.0),
        bounce_center=(0.0, 0.09),
        bounce_strength=0.68,
        bevel_width=0.095,
        slope_strength=1.55,
        spec_power=40.0,
        spec_intensity=1.05,
        rim_glint=0.60,
        ridge_glint_strength=0.46,
    )
    rgb, alpha = alpha_over(rgb, alpha, s_rgb, s_cov * env)

    # 4. Cut Sapphire-Diamond Crystal Heart + Crisp Ice-White Star Flare
    core_d = sd_diamond(x, y, 0.0, 0.09, 0.125, 0.19)
    core_cov = (1.0 - smoothstep(-0.003, 0.003, core_d)) * env
    core_in = np.clip(-core_d / 0.11, 0.0, 1.0)
    # 4-quadrant jewel facet lighting (top-left bright ice-cyan, bottom-right deep sapphire!)
    quad = np.where((x < 0.0) & (y >= 0.09), 1.32,
           np.where((x >= 0.0) & (y >= 0.09), 1.04,
           np.where((x < 0.0) & (y < 0.09), 0.82, 0.56)))
    core_rgb = (
        np.array([0.04, 0.46, 0.96], dtype=np.float32) * (1.0 - core_in[..., None])
        + np.array([0.95, 1.25, 1.40], dtype=np.float32) * core_in[..., None]
    ) * quad[..., None]
    rgb, alpha = alpha_over(rgb, alpha, core_rgb, core_cov)

    flare_v = np.exp(-((ax / 0.017) ** 2)) * np.exp(-(((y - 0.12) / 0.55) ** 2))
    flare_h = np.exp(-(((y - 0.09) / 0.016) ** 2)) * np.exp(-((ax / 0.28) ** 2))
    flare_c = np.exp(-((np.hypot(x, y - 0.09) / 0.11) ** 2))
    rgb, alpha = add_glow(
        rgb,
        alpha,
        np.array([0.55, 0.92, 1.15], dtype=np.float32),
        (0.65 * flare_v + 0.45 * flare_h + 1.05 * flare_c) * env,
        alpha_weight=0.45,
    )

    arr = linear_to_srgb_u8(rgb, alpha * env)
    return Image.fromarray(arr, mode="RGBA").resize((OUT_DIM, OUT_DIM), Image.Resampling.LANCZOS)


# ---------------------------------------------------------------------------
# 2. RED - DARK SIDE GAIN: Sith Jagged Fang-Crown & Fractured Crimson Rift
# ---------------------------------------------------------------------------

def render_dark_icon(dim: int = RENDER_DIM) -> Image.Image:
    """
    Ferocious Sith horned obsidian war-crest & downward executioner fangs split open
    by a blazing blood-crimson jagged lightning fissure (charred obsidian + pure Sith scarlet;
    zero spider legs, zero salmon/peach!).
    """
    x, y = make_grid(dim)
    ax = np.abs(x)
    env = edge_safety_mask(x, y, 0.85, 0.96)

    rgb = np.zeros((dim, dim, 3), dtype=np.float32)
    alpha = np.zeros((dim, dim), dtype=np.float32)

    # 1. Intense deep Sith blood-crimson aura halo (strictly pure red, near-zero G/B!)
    r_core = np.hypot(x * 0.96, (y - 0.02) * 0.92)
    halo = (
        0.58 * np.exp(-((r_core / 0.56) ** 2))
        + 0.46 * np.exp(-((r_core / 0.28) ** 2))
    ) * env
    rgb, alpha = add_glow(rgb, alpha, np.array([1.0, 0.02, 0.03], dtype=np.float32), halo, alpha_weight=0.80)

    # 2. Predatory Sith Downward-Striking Horned Fang-Blades (INVERTED M-arch war-fangs --
    #    dramatically opposite silhouette from Light's open upward U-wings!)
    #    High jagged horned predator shoulders curving violently DOWN into razor obsidian talons!
    predator_fang = sd_polygon(
        ax,
        y,
        [
            (0.24, 0.34),
            (0.46, 0.78),   # wicked jagged upper Sith crown horn!
            (0.56, 0.44),
            (0.84, 0.48),   # serrated outer shoulder barb!
            (0.72, 0.16),
            (0.82, -0.14),  # jagged mid-blade war-spur!
            (0.66, -0.32),
            (0.58, -0.82),  # long brutal downward-striking viper talon!
            (0.42, -0.38),
            (0.46, 0.04),
            (0.36, 0.24),
        ],
    )
    # Sharp inner lower claw-barb framing the central obsidian executioner blade
    inner_fang = sd_polygon(
        ax,
        y,
        [
            (0.20, -0.22),
            (0.38, -0.34),
            (0.30, -0.68),
            (0.18, -0.44),
        ],
    )
    # Central jagged crimson-forged flame-crown apex erupting upward between the horns!
    top_flame = sd_polygon(
        x,
        y,
        [
            (-0.10, 0.38),
            (-0.18, 0.58),
            (-0.05, 0.62),
            (0.03, 0.87),   # jagged asymmetric Sith flame apex!
            (0.12, 0.56),
            (0.19, 0.48),
            (0.10, 0.36),
        ],
    )
    # Heavy downward obsidian executioner chin-dagger (shorter than the long outer talons -> aggressive 3-prong fang maw!)
    bottom_dagger = sd_polygon(
        ax,
        y,
        [
            (0.0, -0.74),
            (0.16, -0.36),
            (0.10, -0.22),
            (0.0, -0.28),
        ],
    )

    outer_armor = np.minimum(np.minimum(predator_fang, inner_fang), np.minimum(top_flame, bottom_dagger))

    # Deep black shadow backing for ferocious silhouette edge pop
    armor_bg = (1.0 - smoothstep(-0.010, 0.024, outer_armor)) * 0.90 * env
    rgb, alpha = alpha_over(rgb, alpha, np.array([0.02, 0.002, 0.004], dtype=np.float32), armor_bg)

    # Forged CHARRED OBSIDIAN & BLOOD-IRON armor (deep dark steel faces + blistering crimson bevel edges!)
    a_rgb, a_cov = shade_chiseled_metal(
        x,
        y,
        outer_armor,
        base_dark=(0.014, 0.003, 0.006),
        base_mid=(0.085, 0.012, 0.018),
        base_hi=(0.46, 0.030, 0.038),
        spec_col=(0.98, 0.14, 0.12),
        rim_col=(1.0, 0.08, 0.07),
        bounce_col=(1.0, 0.04, 0.02),
        bounce_center=(0.0, 0.04),
        bounce_strength=0.90,
        bevel_width=0.085,
        slope_strength=1.55,
        spec_power=26.0,
        spec_intensity=0.95,
        grain_scale=0.055,
        rim_glint=0.92,
        ridge_glint_strength=0.45,
    )
    rgb, alpha = alpha_over(rgb, alpha, a_rgb, a_cov * env)

    # 3. Central Fractured Sith Obsidian Shield-Core violently cleaved by a Jagged Blood-Crimson Rift!
    core_shield = sd_polygon(
        ax,
        y,
        [
            (0.0, 0.60),
            (0.26, 0.34),
            (0.38, 0.04),
            (0.25, -0.34),
            (0.0, -0.66),
        ],
    )
    # Jagged Sith lightning-fracture splitting the obsidian core open!
    rift_main = sd_tapered_curve(
        x,
        y,
        [
            (0.02, 0.64, 0.009),
            (-0.055, 0.34, 0.032),
            (0.060, 0.06, 0.048),
            (-0.052, -0.20, 0.036),
            (0.028, -0.46, 0.020),
            (0.00, -0.68, 0.008),
        ],
        substeps=6,
    )
    rift_r = sd_tapered_curve(
        x,
        y,
        [(0.048, 0.06, 0.020), (0.20, 0.16, 0.012), (0.37, 0.08, 0.005)],
        substeps=5,
    )
    rift_l = sd_tapered_curve(
        x,
        y,
        [(-0.042, -0.15, 0.019), (-0.19, -0.04, 0.011), (-0.36, -0.14, 0.005)],
        substeps=5,
    )
    rift_sdf = np.minimum(rift_main, np.minimum(rift_r, rift_l))
    shield_fractured = smax(core_shield, -rift_sdf, 0.005)

    # Dark recess beneath central obsidian shield
    sh_bg = (1.0 - smoothstep(-0.008, 0.024, core_shield)) * 0.85 * env
    rgb, alpha = alpha_over(rgb, alpha, np.array([0.015, 0.002, 0.003], dtype=np.float32), sh_bg)

    # Blazing pure blood-crimson magma burning inside the shattered obsidian cavity!
    cavity_mask = (1.0 - smoothstep(-0.008, 0.014, core_shield)) * env
    rift_glow = np.exp(-np.maximum(rift_sdf, 0.0) / 0.034) * cavity_mask
    rift_fill = (1.0 - smoothstep(-0.012, 0.004, rift_sdf)) * cavity_mask
    rgb, alpha = add_glow(rgb, alpha, np.array([1.15, 0.03, 0.02], dtype=np.float32), rift_glow * 1.45, alpha_weight=0.86)

    # Fractured charred-obsidian armor plates flanking the burning crimson chasm
    p_rgb, p_cov = shade_chiseled_metal(
        x,
        y,
        shield_fractured,
        base_dark=(0.010, 0.002, 0.004),
        base_mid=(0.068, 0.009, 0.014),
        base_hi=(0.38, 0.024, 0.030),
        spec_col=(0.95, 0.12, 0.10),
        rim_col=(1.0, 0.08, 0.06),
        bounce_col=(1.1, 0.04, 0.02),
        bounce_center=(0.0, 0.0),
        bounce_strength=1.15,
        bevel_width=0.090,
        slope_strength=1.65,
        spec_power=28.0,
        spec_intensity=0.92,
        grain_scale=0.05,
        rim_glint=0.96,
        ridge_glint_strength=0.40,
    )
    # Super-heated blood-red incandescent lip right along the jagged canyon edges
    edge_ember = np.exp(-np.maximum(rift_sdf, 0.0) / 0.020)[..., None]
    p_rgb = p_rgb + np.array([1.25, 0.06, 0.02], dtype=np.float32) * edge_ember * 0.90
    rgb, alpha = alpha_over(rgb, alpha, p_rgb, p_cov * env)

    # Blazing crimson plasma core + ultra-thin molten-gold incandescent seam inside the crack!
    inner_seam = (1.0 - smoothstep(-0.016, -0.003, rift_main)) * env
    rgb, alpha = add_glow(rgb, alpha, np.array([1.25, 0.05, 0.03], dtype=np.float32), rift_fill * 1.35, alpha_weight=0.72)
    rgb, alpha = add_glow(rgb, alpha, np.array([1.65, 0.55, 0.14], dtype=np.float32), inner_seam * 1.10, alpha_weight=0.35)

    # Crimson glowing embers pulsing inside the upper crown flame-spire and horn tips!
    flame_heart = (1.0 - smoothstep(-0.012, 0.004, top_flame + 0.022)) * env
    rgb, alpha = add_glow(rgb, alpha, np.array([1.15, 0.06, 0.03], dtype=np.float32), flame_heart * 0.95, alpha_weight=0.40)
    for tx, ty in [(0.46, 0.76), (-0.46, 0.76), (0.58, -0.80), (-0.58, -0.80), (0.03, 0.84)]:
        tip_g = np.exp(-((np.hypot(x - tx, y - ty) / 0.085) ** 2)) * env
        rgb, alpha = add_glow(rgb, alpha, np.array([1.0, 0.06, 0.04], dtype=np.float32), tip_g * 0.52, alpha_weight=0.35)

    arr = linear_to_srgb_u8(rgb, alpha * env)
    return Image.fromarray(arr, mode="RGBA").resize((OUT_DIM, OUT_DIM), Image.Resampling.LANCZOS)


# ---------------------------------------------------------------------------
# 3. PURPLE - UNDIVIDED / CONVICTION GAIN: Blade-Pierced Eclipse Fulcrum
# ---------------------------------------------------------------------------

def render_purple_icon(dim: int = RENDER_DIM) -> Image.Image:
    x, y = make_grid(dim)
    ax = np.abs(x)
    env = edge_safety_mask(x, y, 0.85, 0.96)

    rgb = np.zeros((dim, dim, 3), dtype=np.float32)
    alpha = np.zeros((dim, dim), dtype=np.float32)

    # 1. Deep royal-amethyst sovereign eclipse aura (rich imperial purple, zero milky fog!)
    r_center = np.hypot(x, y)
    ring_glow = np.exp(-((np.abs(r_center - 0.56) / 0.14) ** 2)) * 0.40
    core_glow = np.exp(-((r_center / 0.38) ** 2)) * 0.58
    halo = (ring_glow + core_glow) * env
    rgb, alpha = add_glow(rgb, alpha, np.array([0.52, 0.08, 1.0], dtype=np.float32), halo, alpha_weight=0.78)

    # 2. Split Twin-Crescent Eclipse Ring (cleaved cleanly at 12 & 6 o'clock by the vertical blade!)
    cresc_l = sd_arc_crescent(
        x,
        y,
        r_mid=0.56,
        half_angle_rad=math.radians(74.0),
        center_angle_rad=math.pi,
        max_half_width=0.105,
        tip_sharpness=0.68,
    )
    cresc_r = sd_arc_crescent(
        x,
        y,
        r_mid=0.56,
        half_angle_rad=math.radians(74.0),
        center_angle_rad=0.0,
        max_half_width=0.105,
        tip_sharpness=0.68,
    )
    groove_l = sd_arc_crescent(
        x,
        y,
        r_mid=0.56,
        half_angle_rad=math.radians(58.0),
        center_angle_rad=math.pi,
        max_half_width=0.017,
        tip_sharpness=0.75,
    )
    groove_r = sd_arc_crescent(
        x,
        y,
        r_mid=0.56,
        half_angle_rad=math.radians(58.0),
        center_angle_rad=0.0,
        max_half_width=0.017,
        tip_sharpness=0.75,
    )
    cresc_l_carved = smax(cresc_l, -groove_l, 0.004)
    cresc_r_carved = smax(cresc_r, -groove_r, 0.004)

    # Sharp horizontal equilibrium fulcrum crossbars
    horiz_bar = sd_polygon(
        ax,
        y,
        [
            (0.18, 0.068),
            (0.64, 0.076),
            (0.86, 0.0),
            (0.64, -0.076),
            (0.18, -0.068),
        ],
    )

    ring_all = np.minimum(np.minimum(cresc_l, cresc_r), horiz_bar)
    ring_bg = (1.0 - smoothstep(-0.010, 0.024, ring_all)) * 0.84 * env
    rgb, alpha = alpha_over(rgb, alpha, np.array([0.025, 0.006, 0.055], dtype=np.float32), ring_bg)

    # Electric imperial-violet plasma burning inside both crescent channels!
    grooves = np.minimum(groove_l, groove_r)
    groove_glow = np.exp(-np.maximum(grooves, 0.0) / 0.020) * (1.0 - smoothstep(-0.01, 0.03, np.minimum(cresc_l, cresc_r))) * env
    rgb, alpha = add_glow(rgb, alpha, np.array([0.66, 0.14, 1.15], dtype=np.float32), groove_glow * 1.25)

    # Horizontal fulcrum crossbar (chiseled dark-silver & royal-violet steel)
    hb_rgb, hb_cov = shade_chiseled_metal(
        x,
        y,
        horiz_bar,
        base_dark=(0.045, 0.020, 0.11),
        base_mid=(0.24, 0.16, 0.44),
        base_hi=(0.76, 0.68, 0.96),
        spec_col=(0.94, 0.88, 1.0),
        rim_col=(0.66, 0.26, 1.0),
        bounce_col=(0.62, 0.16, 1.0),
        bounce_center=(0.0, 0.0),
        bounce_strength=0.65,
        bevel_width=0.070,
        slope_strength=1.50,
        spec_power=34.0,
        spec_intensity=0.92,
        rim_glint=0.64,
    )
    rgb, alpha = alpha_over(rgb, alpha, hb_rgb, hb_cov * env)

    # Left crescent: burnished cool silver-amethyst steel (Light discipline)
    cl_rgb, cl_cov = shade_chiseled_metal(
        x,
        y,
        cresc_l_carved,
        base_dark=(0.055, 0.035, 0.14),
        base_mid=(0.30, 0.24, 0.56),
        base_hi=(0.82, 0.78, 0.98),
        spec_col=(0.96, 0.94, 1.0),
        rim_col=(0.72, 0.40, 1.0),
        bounce_col=(0.62, 0.18, 1.0),
        bounce_center=(0.0, 0.0),
        bounce_strength=0.72,
        bevel_width=0.088,
        slope_strength=1.55,
        spec_power=34.0,
        spec_intensity=0.96,
        rim_glint=0.68,
    )
    rgb, alpha = alpha_over(rgb, alpha, cl_rgb, cl_cov * env)

    # Right crescent: deeper forged twilight-obsidian amethyst steel (Dark resolve)
    cr_rgb, cr_cov = shade_chiseled_metal(
        x,
        y,
        cresc_r_carved,
        base_dark=(0.028, 0.010, 0.075),
        base_mid=(0.18, 0.085, 0.36),
        base_hi=(0.64, 0.42, 0.92),
        spec_col=(0.88, 0.72, 1.0),
        rim_col=(0.68, 0.22, 1.0),
        bounce_col=(0.66, 0.14, 1.0),
        bounce_center=(0.0, 0.0),
        bounce_strength=0.80,
        bevel_width=0.088,
        slope_strength=1.60,
        spec_power=32.0,
        spec_intensity=0.95,
        rim_glint=0.74,
    )
    rgb, alpha = alpha_over(rgb, alpha, cr_rgb, cr_cov * env)

    # 3. Tall Sovereign Double-Edged Vertical Fulcrum Blade piercing clean through the eclipse!
    blade_sdf = sd_polygon(
        ax,
        y,
        [
            (0.0, 0.87),
            (0.115, 0.54),
            (0.155, 0.18),
            (0.215, 0.0),
            (0.155, -0.18),
            (0.115, -0.54),
            (0.0, -0.87),
        ],
    )
    fuller = sd_polygon(
        ax,
        y,
        [
            (0.0, 0.72),
            (0.026, 0.44),
            (0.030, -0.44),
            (0.0, -0.72),
        ],
    )
    blade_carved = smax(blade_sdf, -fuller, 0.004)

    blade_sh = (1.0 - smoothstep(-0.010, 0.026, blade_sdf)) * 0.82 * env
    rgb, alpha = alpha_over(rgb, alpha, np.array([0.020, 0.005, 0.048], dtype=np.float32), blade_sh)

    bl_rgb, bl_cov = shade_chiseled_metal(
        x,
        y,
        blade_carved,
        base_dark=(0.042, 0.016, 0.11),
        base_mid=(0.28, 0.18, 0.52),
        base_hi=(0.86, 0.80, 1.0),
        spec_col=(0.98, 0.94, 1.0),
        rim_col=(0.76, 0.34, 1.0),
        bounce_col=(0.68, 0.20, 1.0),
        bounce_center=(0.0, 0.0),
        bounce_strength=0.72,
        bevel_width=0.11,
        slope_strength=1.65,
        spec_power=40.0,
        spec_intensity=1.05,
        rim_glint=0.72,
        ridge_glint_strength=0.48,
    )
    rgb, alpha = alpha_over(rgb, alpha, bl_rgb, bl_cov * env)

    # Vivid imperial-amethyst plasma fuller down the blade spine
    fuller_in = (1.0 - smoothstep(-0.007, 0.006, fuller)) * env
    fuller_halo = np.exp(-np.maximum(fuller, 0.0) / 0.024) * (1.0 - smoothstep(-0.01, 0.03, blade_sdf)) * env
    rgb, alpha = add_glow(rgb, alpha, np.array([0.64, 0.14, 1.15], dtype=np.float32), fuller_halo * 1.25, alpha_weight=0.68)
    rgb, alpha = add_glow(rgb, alpha, np.array([1.15, 0.72, 1.45], dtype=np.float32), fuller_in * 1.05, alpha_weight=0.38)

    # 4. Central Jewel-Cut Royal Amethyst Fulcrum Diamond Heart!
    gem_outer = sd_diamond(x, y, 0.0, 0.0, 0.20, 0.26)
    gem_inner = sd_diamond(x, y, 0.0, 0.0, 0.142, 0.192)
    bezel_sdf = smax(gem_outer, -gem_inner, 0.003)
    bz_rgb, bz_cov = shade_chiseled_metal(
        x,
        y,
        bezel_sdf,
        base_dark=(0.05, 0.02, 0.12),
        base_mid=(0.34, 0.26, 0.62),
        base_hi=(0.94, 0.90, 1.0),
        spec_col=(1.0, 0.98, 1.0),
        rim_col=(0.80, 0.44, 1.0),
        bounce_col=(0.70, 0.22, 1.0),
        bounce_center=(0.0, 0.0),
        bounce_strength=0.75,
        bevel_width=0.032,
        slope_strength=1.55,
        spec_power=42.0,
        spec_intensity=1.1,
        rim_glint=0.78,
    )
    rgb, alpha = alpha_over(rgb, alpha, bz_rgb, bz_cov * env)

    gem_cov = (1.0 - smoothstep(-0.003, 0.003, gem_inner)) * env
    gem_depth = np.clip(-gem_inner / 0.12, 0.0, 1.0)
    # Sharp 4-facet gemstone light-vs-deep-amethyst contrast!
    quad = np.where((x < 0.0) & (y >= 0.0), 1.35,
           np.where((x >= 0.0) & (y >= 0.0), 0.96,
           np.where((x < 0.0) & (y < 0.0), 0.78, 0.48)))
    gem_rgb = (
        np.array([0.32, 0.03, 0.78], dtype=np.float32) * (1.0 - gem_depth[..., None])
        + np.array([1.05, 0.56, 1.45], dtype=np.float32) * gem_depth[..., None]
    ) * quad[..., None]
    rgb, alpha = alpha_over(rgb, alpha, gem_rgb, gem_cov)

    spark = np.exp(-((np.hypot(x, y) / 0.092) ** 2)) * env
    rgb, alpha = add_glow(rgb, alpha, np.array([0.85, 0.46, 1.25], dtype=np.float32), spark * 1.0, alpha_weight=0.42)

    arr = linear_to_srgb_u8(rgb, alpha * env)
    return Image.fromarray(arr, mode="RGBA").resize((OUT_DIM, OUT_DIM), Image.Resampling.LANCZOS)


# ---------------------------------------------------------------------------
# Uncompressed 32-bit BGRA TGA Writer (KOTOR II `img_type=2, bpp=32, desc=0x08`)
# ---------------------------------------------------------------------------

def save_kotor_tga(img: Image.Image, path: Path) -> None:
    """Writes uncompressed 32-bit BGRA bottom-left origin TGA matching `pr_iundiv.tga`."""
    rgba = np.asarray(img.convert("RGBA"), dtype=np.uint8)
    h, w, _ = rgba.shape
    bgra = rgba[::-1, :, [2, 1, 0, 3]].tobytes()
    header = struct.pack(
        "<BBBHHBHHHHBB",
        0,
        0,
        2,
        0, 0, 0,
        0, 0,
        w, h,
        32,
        0x08,
    )
    footer = b"\x00" * 8 + b"TRUEVISION-XFILE.\x00"
    path.parent.mkdir(parents=True, exist_ok=True)
    with open(path, "wb") as f:
        f.write(header)
        f.write(bgra)
        f.write(footer)


# ---------------------------------------------------------------------------
# High-Res QA Contact Sheet (256px Macro + 64px/32px HUD Toast + Silhouettes + Alpha)
# ---------------------------------------------------------------------------

def load_font(size: int) -> ImageFont.ImageFont:
    for cand in [
        r"C:\Windows\Fonts\seguisb.ttf",
        r"C:\Windows\Fonts\consolab.ttf",
        r"C:\Windows\Fonts\arialbd.ttf",
    ]:
        if os.path.isfile(cand):
            try:
                return ImageFont.truetype(cand, size)
            except OSError:
                pass
    return ImageFont.load_default()


def build_contact_sheet(
    icons: dict[str, Image.Image],
    out_path: Path,
) -> None:
    W, H = 1280, 1080
    sheet = Image.new("RGBA", (W, H), (8, 16, 20, 255))
    draw = ImageDraw.Draw(sheet)

    f_title = load_font(22)
    f_sub = load_font(15)
    f_small = load_font(13)
    f_toast = load_font(15)

    draw.rectangle([0, 0, W, 56], fill=(10, 24, 28, 255))
    draw.line([0, 56, W, 56], fill=(46, 198, 178, 255), width=2)
    draw.text(
        (24, 14),
        "PROJECT REDEMPTION // ALIGNMENT GAIN ICONS QA SHEET (256px / 64px / 32px / HUD TOAST / SILHOUETTE / ALPHA)",
        fill=(220, 250, 245, 255),
        font=f_title,
    )

    specs = [
        ("light", "BLUE // LIGHT SIDE GAIN", "pr_align_light.png", "LIGHT SIDE POINTS GAINED", (88, 214, 255, 255), (12, 36, 56, 238)),
        ("dark", "RED // DARK SIDE GAIN", "pr_align_dark.png", "DARK SIDE POINTS GAINED", (252, 58, 64, 255), (50, 10, 15, 238)),
        ("purple", "PURPLE // UNDIVIDED GAIN", "pr_align_purple.png", "UNDIVIDED POINTS GAINED", (196, 100, 255, 255), (36, 12, 58, 238)),
    ]

    col_w = 400
    col_x0 = [32, 440, 848]

    # --- ROW 1: 256x256 Macro Inspection ---
    draw.text((32, 70), "ROW 1: 256x256 MACRO ON DARK KOTOR II HUD SLATE (#061014)", fill=(132, 212, 200, 255), font=f_sub)
    for idx, (key, title, fname, _toast, accent, _bg) in enumerate(specs):
        cx = col_x0[idx]
        box = [cx, 98, cx + col_w - 16, 404]
        draw.rectangle(box, fill=(6, 16, 20, 255), outline=accent, width=2)
        draw.text((cx + 14, 106), f"{title}  ({fname})", fill=accent, font=f_sub)
        im = icons[key]
        ix = cx + (col_w - 16 - 256) // 2
        iy = 136
        draw.rectangle([ix - 2, iy - 2, ix + 258, iy + 258], outline=(28, 56, 62, 180), width=1)
        sheet.alpha_composite(im, (ix, iy))

    # --- ROW 2: 64px, 40px, 32px HUD Scale + Simulated Live HUD Toasts ---
    draw.text((32, 422), "ROW 2: 64px / 40px / 32px SCALE CHECK & SIMULATED LIVE HUD TOAST BANNERS", fill=(132, 212, 200, 255), font=f_sub)
    for idx, (key, _title, _fname, toast_txt, accent, toast_bg) in enumerate(specs):
        cx = col_x0[idx]
        panel = [cx, 448, cx + col_w - 16, 678]
        draw.rectangle(panel, fill=(7, 17, 21, 255), outline=(42, 118, 112, 255), width=1)

        im = icons[key]
        sx = cx + 22
        for sz in (64, 40, 32):
            scaled = im.resize((sz, sz), Image.Resampling.LANCZOS)
            sy = 470 + (64 - sz) // 2
            draw.rectangle([sx - 4, sy - 4, sx + sz + 4, sy + sz + 4], fill=(4, 10, 14, 255), outline=(36, 74, 82, 255), width=1)
            sheet.alpha_composite(scaled, (sx, sy))
            draw.text((sx, 542), f"{sz}px", fill=(170, 216, 210, 255), font=f_small)
            sx += sz + 44

        tx, ty, tw, th = cx + 16, 578, col_w - 48, 56
        draw.rectangle([tx, ty, tx + tw, ty + th], fill=toast_bg, outline=accent, width=2)
        draw.rectangle([tx + 2, ty + 2, tx + 6, ty + th - 2], fill=accent)
        toast_icon = im.resize((40, 40), Image.Resampling.LANCZOS)
        sheet.alpha_composite(toast_icon, (tx + 14, ty + 8))
        draw.text((tx + 64, ty + 11), toast_txt, fill=(238, 250, 248, 255), font=f_toast)
        sub_txt = {
            "light": "+5 Alignment Shift  |  Jedi Equilibrium",
            "dark": "+5 Alignment Shift  |  Ruthless Judgment",
            "purple": "+2 Conviction  |  Sovereign Balance",
        }[key]
        draw.text((tx + 64, ty + 32), sub_txt, fill=accent, font=f_small)

        draw.rectangle([tx, ty + 64, tx + tw, ty + 90], fill=(8, 28, 30, 245), outline=(44, 152, 144, 220), width=1)
        mini_icon = im.resize((24, 24), Image.Resampling.LANCZOS)
        sheet.alpha_composite(mini_icon, (tx + 8, ty + 65))
        draw.text((tx + 40, ty + 70), toast_txt.title(), fill=accent, font=f_small)

    # --- ROW 3: Silhouette Distinctness + Checkerboard Alpha Edge Audit ---
    draw.text((32, 698), "ROW 3: SILHOUETTE-ONLY DISTINCTNESS TEST (96px & 32px) + TRANSPARENCY / ZERO-CLIPPING EDGE AUDIT", fill=(132, 212, 200, 255), font=f_sub)
    cb = Image.new("RGBA", (180, 180))
    cb_px = cb.load()
    for yy in range(180):
        for xx in range(180):
            c = 58 if ((xx // 12) + (yy // 12)) % 2 == 0 else 36
            cb_px[xx, yy] = (c, c + 4, c + 6, 255)

    for idx, (key, title, _fname, _toast, accent, _bg) in enumerate(specs):
        cx = col_x0[idx]
        panel = [cx, 724, cx + col_w - 16, 1044]
        draw.rectangle(panel, fill=(7, 17, 21, 255), outline=(42, 118, 112, 255), width=1)

        im = icons[key]
        arr = np.asarray(im, dtype=np.uint8)
        sil_arr = np.zeros_like(arr)
        sil_mask = arr[..., 3] >= 96
        sil_arr[sil_mask] = [245, 250, 252, 255]
        sil_im = Image.fromarray(sil_arr, mode="RGBA")

        draw.text((cx + 16, 736), "SILHOUETTE (96px / 32px)", fill=(195, 224, 220, 255), font=f_small)
        draw.rectangle([cx + 16, 760, cx + 116, 860], fill=(4, 8, 12, 255), outline=(52, 84, 92, 255), width=1)
        sheet.alpha_composite(sil_im.resize((96, 96), Image.Resampling.LANCZOS), (cx + 18, 762))
        draw.rectangle([cx + 16, 876, cx + 56, 916], fill=(4, 8, 12, 255), outline=(52, 84, 92, 255), width=1)
        sheet.alpha_composite(sil_im.resize((32, 32), Image.Resampling.LANCZOS), (cx + 20, 880))

        a_ch = arr[..., 3]
        border_max = int(max(a_ch[0, :].max(), a_ch[-1, :].max(), a_ch[:, 0].max(), a_ch[:, -1].max()))
        opaque_pct = 100.0 * float((a_ch >= 200).sum()) / float(a_ch.size)
        draw.text((cx + 16, 940), f"Border Max Alpha: {border_max}/255", fill=(112, 244, 176, 255) if border_max == 0 else (255, 92, 92, 255), font=f_small)
        draw.text((cx + 16, 962), f"Solid Fill Ratio: {opaque_pct:.1f}%", fill=(180, 220, 216, 255), font=f_small)
        draw.text((cx + 16, 984), f"Resolution: {im.size[0]}x{im.size[1]} RGBA", fill=(180, 220, 216, 255), font=f_small)
        draw.text((cx + 16, 1006), title.split("//")[1].strip(), fill=accent, font=f_small)

        draw.text((cx + 182, 736), "ALPHA CHECKERBOARD (180px)", fill=(195, 224, 220, 255), font=f_small)
        sheet.paste(cb, (cx + 182, 760))
        sheet.alpha_composite(im.resize((180, 180), Image.Resampling.LANCZOS), (cx + 182, 760))
        draw.rectangle([cx + 182, 760, cx + 362, 940], outline=accent, width=1)

    out_path.parent.mkdir(parents=True, exist_ok=True)
    sheet.save(out_path)


def verify_icons(icons: dict[str, Image.Image]) -> None:
    masks: dict[str, np.ndarray] = {}
    for key, im in icons.items():
        assert im.size == (OUT_DIM, OUT_DIM), f"{key} wrong size: {im.size}"
        assert im.mode == "RGBA", f"{key} wrong mode: {im.mode}"
        a = np.asarray(im, dtype=np.uint8)[..., 3]
        border_max = int(max(a[0, :].max(), a[-1, :].max(), a[:, 0].max(), a[:, -1].max()))
        assert border_max == 0, f"{key} clipped edge! border_max_alpha={border_max}"
        masks[key] = a >= 128
        fill = float(masks[key].mean())
        assert 0.14 <= fill <= 0.65, f"{key} fill ratio out of iconic range: {fill:.3f}"
        print(f"  [OK] pr_align_{key}: {im.size[0]}x{im.size[1]} RGBA, border_alpha={border_max}, silhouette_fill={fill*100:.1f}%")

    for a_key, b_key in [("light", "dark"), ("light", "purple"), ("dark", "purple")]:
        inter = float((masks[a_key] & masks[b_key]).sum())
        union = float((masks[a_key] | masks[b_key]).sum())
        iou = inter / max(union, 1.0)
        print(f"  [SILHOUETTE IoU] {a_key} vs {b_key} = {iou:.3f}")
        assert iou < 0.60, f"Silhouettes {a_key} and {b_key} are too similar! IoU={iou:.3f}"


def main() -> None:
    parser = argparse.ArgumentParser(description="Build Project Redemption Blue/Red/Purple Alignment Gain icons.")
    parser.add_argument(
        "--out-dir",
        type=Path,
        default=Path(r"C:\Users\Jack\project-redemption\pack\ui"),
        help="Destination directory for pr_align_{light,dark,purple}.{png,tga}",
    )
    parser.add_argument(
        "--contact-sheet",
        type=Path,
        default=None,
        help="Optional path to save the high-res multi-scale QA contact sheet PNG",
    )
    parser.add_argument(
        "--mirror-dir",
        type=Path,
        default=None,
        help="Optional secondary pack/ui mirror directory",
    )
    args = parser.parse_args()

    print("Rendering 1024x1024 supersampled alignment gain icons -> 256x256 RGBA (v2 chiseled PBR)...")
    builders: dict[str, Callable[[int], Image.Image]] = {
        "light": render_light_icon,
        "dark": render_dark_icon,
        "purple": render_purple_icon,
    }
    icons = {k: fn(RENDER_DIM) for k, fn in builders.items()}
    verify_icons(icons)

    out_dirs = [args.out_dir]
    if args.mirror_dir is not None and args.mirror_dir.resolve() != args.out_dir.resolve():
        out_dirs.append(args.mirror_dir)

    for d in out_dirs:
        d.mkdir(parents=True, exist_ok=True)
        for key, im in icons.items():
            png_path = d / f"pr_align_{key}.png"
            tga_path = d / f"pr_align_{key}.tga"
            im.save(png_path, format="PNG")
            save_kotor_tga(im, tga_path)
            print(f"  Wrote {png_path} ({png_path.stat().st_size} B) & {tga_path} ({tga_path.stat().st_size} B)")

    if args.contact_sheet is not None:
        build_contact_sheet(icons, args.contact_sheet)
        print(f"  Wrote QA contact sheet: {args.contact_sheet}")


if __name__ == "__main__":
    main()
