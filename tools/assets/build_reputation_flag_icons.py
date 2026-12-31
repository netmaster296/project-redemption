#!/usr/bin/env python3
"""Generate stylized KOTOR II White Flag (Rep Gained) and Black Flag (Rep Lost) UI icons.

Outputs 256x256 RGBA PNG and uncompressed 32-bit BGRA TGA assets under `pack/ui/`:
  - `pack/ui/pr_rep_flag_pos.png` / `.tga`  (Stylized White Flag -- Reputation Gained)
  - `pack/ui/pr_rep_flag_neg.png` / `.tga`  (Stylized Black Flag -- Reputation Lost)

Pure ASCII, deterministic procedural 4x supersampled (1024x1024 -> 256x256 Lanczos) build
with high-contrast silhouettes engineered for crisp 32x32 px readability on KOTOR II's
dark translucent `statussummary_p` panel.
"""

from __future__ import annotations

import argparse
import math
import struct
from pathlib import Path

import numpy as np
from PIL import Image, ImageDraw, ImageFont


SUPERSAMPLE = 1024
OUT_SIZE = 256
TGA_FOOTER = b"\x00\x00\x00\x00\x00\x00\x00\x00TRUEVISION-XFILE.\x00"


def smoothstep(edge0: float, edge1: float, x: np.ndarray) -> np.ndarray:
    t = np.clip((x - edge0) / (edge1 - edge0), 0.0, 1.0)
    return t * t * (3.0 - 2.0 * t)


def sd_segment(
    px: np.ndarray,
    py: np.ndarray,
    ax: float,
    ay: float,
    bx: float,
    by: float,
) -> tuple[np.ndarray, np.ndarray, np.ndarray]:
    """Return (distance, t in [0,1], signed perpendicular offset) to segment AB."""
    vx = bx - ax
    vy = by - ay
    seg_len = math.hypot(vx, vy)
    ux = vx / seg_len
    uy = vy / seg_len
    dx = px - ax
    dy = py - ay
    proj = dx * ux + dy * uy
    t = np.clip(proj / seg_len, 0.0, 1.0)
    cx = ax + t * vx
    cy = ay + t * vy
    dist = np.hypot(px - cx, py - cy)
    # Signed normal (+ to right of A->B when A is top and B is bottom)
    perp = dx * (-uy) + dy * ux
    return dist, t, perp


def sd_diamond(
    px: np.ndarray,
    py: np.ndarray,
    cx: float,
    cy: float,
    rx: float,
    ry: float,
    angle_rad: float,
) -> np.ndarray:
    ca = math.cos(-angle_rad)
    sa = math.sin(-angle_rad)
    dx = px - cx
    dy = py - cy
    lx = dx * ca - dy * sa
    ly = dx * sa + dy * ca
    return (np.abs(lx) / rx + np.abs(ly) / ry - 1.0) * min(rx, ry)


def alpha_over(dst: np.ndarray, src: np.ndarray) -> np.ndarray:
    """Composite straight-alpha float32 RGBA `src` over `dst`."""
    sa = src[..., 3:4]
    da = dst[..., 3:4]
    out_a = sa + da * (1.0 - sa)
    safe_a = np.where(out_a > 1e-6, out_a, 1.0)
    out_rgb = (src[..., :3] * sa + dst[..., :3] * da * (1.0 - sa)) / safe_a
    out = np.zeros_like(dst)
    out[..., :3] = np.clip(out_rgb, 0.0, 1.0)
    out[..., 3:4] = np.clip(out_a, 0.0, 1.0)
    return out


def make_layer(rgb: np.ndarray, alpha: np.ndarray) -> np.ndarray:
    out = np.zeros((rgb.shape[0], rgb.shape[1], 4), dtype=np.float32)
    out[..., :3] = np.clip(rgb, 0.0, 1.0)
    out[..., 3] = np.clip(alpha, 0.0, 1.0)
    return out


def render_flag_icon(positive: bool) -> Image.Image:
    """Render a stylized 256x256 RGBA White Flag (`positive=True`) or Black Flag (`positive=False`)."""
    n = SUPERSAMPLE
    ys, xs = np.mgrid[0:n, 0:n].astype(np.float32)
    x = (xs + 0.5) / n
    y = (ys + 0.5) / n

    # Staff geometry: heroic slight lean (~8 deg) so the banner reads dynamically at 32px.
    staff_top = (0.295, 0.145)
    staff_bot = (0.215, 0.890)
    staff_dx = staff_bot[0] - staff_top[0]
    staff_dy = staff_bot[1] - staff_top[1]
    staff_len = math.hypot(staff_dx, staff_dy)
    # Unit tangent going down the staff, and unit normal pointing right (into the banner).
    tx, ty = staff_dx / staff_len, staff_dy / staff_len
    nx, ny = ty, -tx
    lean_angle = math.atan2(-staff_dx, staff_dy)

    # Local coordinates relative to banner attachment origin near staff top.
    orig_x = staff_top[0] + tx * 0.055
    orig_y = staff_top[1] + ty * 0.055
    rel_x = x - orig_x
    rel_y = y - orig_y
    # `u`: horizontal span along banner fly (0 at pole -> 1 at tip), `v`: vertical hoist (0 top -> 1 bottom).
    banner_len = 0.600
    banner_hoist = 0.470
    u = (rel_x * nx + rel_y * ny) / banner_len
    v_raw = (rel_x * tx + rel_y * ty) / banner_hoist

    # Graceful S-curve cloth billow in hoist direction and 3D depth wave z(u, v).
    u_clamped = np.clip(u, 0.0, 1.2)
    billow_y = (
        0.095 * np.sin(u_clamped * 1.48 * math.pi) * (0.28 + 0.72 * smoothstep(0.0, 0.35, u_clamped))
        - 0.040 * (u_clamped ** 1.7)
    )
    # Slight vertical flutter ripple near the fly edge.
    v = v_raw - billow_y

    # Subtle taper along the banner (classic Old Republic swallowtail pennant).
    taper = 0.055 * u_clamped
    v_top = taper
    v_bot = 1.0 - taper

    # Swallowtail V-notch on the trailing edge (u_right depends on distance from vertical center).
    v_center = 0.5
    v_dist_mid = np.abs(v - v_center) / np.maximum(0.5 - taper, 0.25)
    # Unmistakable swallowtail cut with generous cloth body at 32px.
    notch_depth = 0.195 if positive else 0.215
    u_right = 1.0 - notch_depth * (1.0 - np.clip(v_dist_mid, 0.0, 1.0))

    # For Black Flag, add two subtle weathered battle notches along the outer fly edge.
    if not positive:
        nick1 = 0.038 * np.exp(-((v - 0.21) / 0.028) ** 2)
        nick2 = 0.046 * np.exp(-((v - 0.79) / 0.030) ** 2)
        u_right = u_right - nick1 - nick2

    # Analytic signed distance inside the banner cloth (in normalized canvas units).
    d_left = (0.012 - u) * banner_len
    d_right = (u - u_right) * banner_len
    d_top = (v_top - v) * banner_hoist
    d_bot = (v - v_bot) * banner_hoist

    # Smooth-max join for sharp heraldic corners with tiny anti-aliased bevel.
    cloth_sd = np.maximum(np.maximum(d_left, d_right), np.maximum(d_top, d_bot))
    # Edge distance inward from the boundary (positive inside cloth).
    in_dist = -cloth_sd
    cloth_mask = smoothstep(0.0045, -0.0045, cloth_sd)

    # 3D cloth fold normal for sculptural lighting (never flat).
    # Two clean broad folds so it reads crisply even downsampled to 32px.
    phase = u_clamped * 2.15 * math.pi - 0.35 + (v - 0.5) * 0.45
    dz_du = 0.52 * np.cos(phase) - 0.14 * np.sin(u_clamped * 4.0 * math.pi)
    dz_dv = 0.16 * np.sin(phase) * (v - 0.5)
    # Light from top-left-front.
    lx, ly, lz = -0.45, -0.35, 0.82
    inv_n = 1.0 / np.sqrt(dz_du * dz_du + dz_dv * dz_dv + 1.0)
    fnx, fny, fnz = -dz_du * inv_n, -dz_dv * inv_n, inv_n
    ndotl = np.clip(fnx * lx + fny * ly + fnz * lz, 0.0, 1.0)
    # Soft directional sheen on wave crests.
    crest = np.clip(0.5 + 0.5 * np.sin(phase), 0.0, 1.0)
    # Subtle micro-weave fabric texture (high frequency, subdued).
    weave = 0.015 * np.sin(u * 140.0) * np.sin(v * 110.0)

    # --- Layer 0: Subtle Outer Aura Glow (matches pr_align_*.png visual family) ---
    canvas = np.zeros((n, n, 4), dtype=np.float32)

    staff_d, staff_t, staff_perp = sd_segment(
        x, y, staff_top[0], staff_top[1], staff_bot[0], staff_bot[1]
    )
    finial_cx = staff_top[0] - tx * 0.036
    finial_cy = staff_top[1] - ty * 0.036
    finial_sd = sd_diamond(x, y, finial_cx, finial_cy, 0.034, 0.068, lean_angle)
    pommel_sd = sd_diamond(x, y, staff_bot[0] + tx * 0.012, staff_bot[1] + ty * 0.012, 0.025, 0.032, lean_angle)
    union_sd = np.minimum(
        cloth_sd,
        np.minimum(staff_d - 0.022, np.minimum(finial_sd, pommel_sd)),
    )

    if positive:
        # Soft luminous pearl-ice outer halo
        halo_a = 0.34 * np.exp(-np.maximum(union_sd, 0.0) / 0.042) * smoothstep(0.12, 0.008, union_sd)
        halo_rgb = np.zeros((n, n, 3), dtype=np.float32)
        halo_rgb[..., 0] = 0.80
        halo_rgb[..., 1] = 0.91
        halo_rgb[..., 2] = 1.00
    else:
        # Tight, restrained pewter-crimson rim aura so obsidian flag separates cleanly from dark UI
        # without washing out the black banner into red!
        halo_a = 0.28 * np.exp(-np.maximum(union_sd, 0.0) / 0.028) * smoothstep(0.085, 0.006, union_sd)
        halo_rgb = np.zeros((n, n, 3), dtype=np.float32)
        halo_rgb[..., 0] = 0.68
        halo_rgb[..., 1] = 0.22
        halo_rgb[..., 2] = 0.25
    canvas = alpha_over(canvas, make_layer(halo_rgb, halo_a))

    # --- Layer 1: Banner Cloth ---
    cloth_rgb = np.zeros((n, n, 3), dtype=np.float32)
    if positive:
        # Sculpted ivory / pearl-white cloth with refined silver-blue fold depth so wave reads cleanly.
        shade = 0.36 + 0.56 * ndotl + 0.14 * crest + weave
        shade = np.clip(shade, 0.42, 1.06)
        base_r = np.clip(0.82 * shade + 0.17, 0.0, 1.0)
        base_g = np.clip(0.86 * shade + 0.15, 0.0, 1.0)
        base_b = np.clip(0.93 * shade + 0.10, 0.0, 1.0)

        # Crisp diplomatic silver-blue inner piping stripe inset from edge.
        piping = smoothstep(0.014, 0.020, in_dist) * smoothstep(0.032, 0.026, in_dist)
        # Bright pure-white outer rim bevel (0..0.015 inward).
        outer_rim = smoothstep(0.017, 0.006, in_dist)

        # Subtle Old Republic 4-point diplomatic star & twin honor bars in center of banner.
        scx, scy = 0.41, 0.50
        du = (u - scx) * (banner_len / banner_hoist)
        dv = v - scy
        r_star = np.hypot(du, dv)
        ang = np.arctan2(dv, du)
        star_shape = np.abs(np.cos(2.0 * ang)) ** 3.2
        star_rad = 0.055 + 0.130 * star_shape
        star_mask = smoothstep(star_rad + 0.014, star_rad - 0.010, r_star)
        ring_mask = smoothstep(0.115, 0.105, np.abs(r_star - 0.130) * 8.0) * smoothstep(0.165, 0.125, r_star)
        bar_mask = (
            smoothstep(0.014, 0.004, np.abs(dv))
            * smoothstep(0.10, 0.14, np.abs(du))
            * smoothstep(0.26, 0.22, np.abs(du))
        )
        emblem = np.clip(np.maximum(star_mask, np.maximum(ring_mask * 0.45, bar_mask * 0.85)), 0.0, 1.0)

        # Composite subtle cool steel-cyan emblem + silver-slate piping over ivory silk.
        r = base_r * (1.0 - 0.26 * piping) + 0.54 * 0.26 * piping
        g = base_g * (1.0 - 0.20 * piping) + 0.72 * 0.20 * piping
        b = base_b * (1.0 - 0.10 * piping) + 0.90 * 0.10 * piping

        r = r * (1.0 - 0.30 * emblem) + 0.46 * 0.30 * emblem
        g = g * (1.0 - 0.22 * emblem) + 0.68 * 0.22 * emblem
        b = b * (1.0 - 0.08 * emblem) + 0.92 * 0.08 * emblem

        # Crisp luminous white outer bevel so White Flag pops unmistakably.
        r = r * (1.0 - 0.60 * outer_rim) + 1.00 * 0.60 * outer_rim
        g = g * (1.0 - 0.60 * outer_rim) + 1.00 * 0.60 * outer_rim
        b = b * (1.0 - 0.60 * outer_rim) + 1.00 * 0.60 * outer_rim

        # Subtle dark pole-side contact shadow where cloth wraps onto staff.
        pole_ao = smoothstep(0.0, 0.075, u)
        ao = 0.80 + 0.20 * pole_ao
        cloth_rgb[..., 0] = r * ao
        cloth_rgb[..., 1] = g * ao
        cloth_rgb[..., 2] = b * ao
    else:
        # Stark obsidian-black core cloth with tactile satin-charcoal billow crest so it reads
        # as a solid, heavy obsidian banner (never hollow or faded) even at 32px!
        shade = 0.20 + 0.65 * ndotl + 0.25 * crest + weave
        base_r = np.clip(0.032 + 0.115 * shade, 0.025, 0.18)
        base_g = np.clip(0.036 + 0.125 * shade, 0.028, 0.20)
        base_b = np.clip(0.048 + 0.148 * shade, 0.035, 0.24)

        # Crisp brushed-gunmetal outer contour (refined width so obsidian body stays dominant at 32px).
        outer_steel = smoothstep(0.017, 0.009, in_dist)
        steel_lit = 0.56 + 0.44 * ndotl
        sr = np.clip(0.66 * steel_lit + 0.14, 0.0, 0.88)
        sg = np.clip(0.71 * steel_lit + 0.14, 0.0, 0.90)
        sb = np.clip(0.78 * steel_lit + 0.14, 0.0, 0.94)

        # Muted-crimson inner heraldic piping stripe (`0.016..0.032` inward).
        inner_crim = smoothstep(0.013, 0.018, in_dist) * smoothstep(0.034, 0.027, in_dist)
        crim_lit = 0.55 + 0.48 * ndotl
        cr = np.clip(0.70 * crim_lit, 0.0, 0.84)
        cg = np.clip(0.14 * crim_lit, 0.0, 0.24)
        cb = np.clip(0.16 * crim_lit, 0.0, 0.26)

        # Subtle broken-ward / chevron emblem in dark muted crimson & gunmetal center.
        scx, scy = 0.41, 0.50
        du = (u - scx) * (banner_len / banner_hoist)
        dv = v - scy
        diag1 = np.abs(du - dv)
        diag2 = np.abs(du + dv)
        in_x_box = smoothstep(0.165, 0.135, np.maximum(np.abs(du), np.abs(dv)))
        x_mark = (
            np.maximum(smoothstep(0.030, 0.014, diag1), smoothstep(0.030, 0.014, diag2))
            * in_x_box
        )
        x_core = (
            np.maximum(smoothstep(0.012, 0.004, diag1), smoothstep(0.012, 0.004, diag2))
            * in_x_box
        )

        r, g, b = base_r, base_g, base_b
        r = r * (1.0 - 0.65 * x_mark) + cr * 0.65 * x_mark
        g = g * (1.0 - 0.65 * x_mark) + cg * 0.65 * x_mark
        b = b * (1.0 - 0.65 * x_mark) + cb * 0.65 * x_mark

        r = r * (1.0 - 0.50 * x_core) + 0.10 * 0.50 * x_core
        g = g * (1.0 - 0.50 * x_core) + 0.11 * 0.50 * x_core
        b = b * (1.0 - 0.50 * x_core) + 0.14 * 0.50 * x_core

        r = r * (1.0 - 0.88 * inner_crim) + cr * 0.88 * inner_crim
        g = g * (1.0 - 0.88 * inner_crim) + cg * 0.88 * inner_crim
        b = b * (1.0 - 0.88 * inner_crim) + cb * 0.88 * inner_crim

        r = r * (1.0 - outer_steel) + sr * outer_steel
        g = g * (1.0 - outer_steel) + sg * outer_steel
        b = b * (1.0 - outer_steel) + sb * outer_steel

        pole_ao = smoothstep(0.0, 0.06, u)
        ao = 0.86 + 0.14 * pole_ao
        cloth_rgb[..., 0] = r * ao
        cloth_rgb[..., 1] = g * ao
        cloth_rgb[..., 2] = b * ao

    canvas = alpha_over(canvas, make_layer(cloth_rgb, cloth_mask))

    # --- Layer 2: KOTOR II Metallic Flagstaff, Collar Rings, Finial & Base Pommel ---
    pole_half_w = 0.022
    pole_sd = staff_d - pole_half_w
    pole_mask = smoothstep(0.004, -0.004, pole_sd)

    # Cylindrical metallic shading across staff width (`staff_perp` in [-pole_half_w, +pole_half_w]).
    cyl_u = np.clip(staff_perp / pole_half_w, -1.0, 1.0)
    # Bright specular highlight along the left-front ridge of the shaft.
    cyl_spec = np.exp(-((cyl_u + 0.38) / 0.32) ** 2)
    cyl_diff = np.clip(0.55 - 0.42 * cyl_u, 0.12, 1.0)

    # Twin grommet collar bands where the banner anchors to the staff.
    collar1 = np.exp(-((staff_t - 0.085) / 0.018) ** 2)
    collar2 = np.exp(-((staff_t - 0.640) / 0.018) ** 2)
    collar_mid = np.exp(-((staff_t - 0.362) / 0.013) ** 2)
    collars = np.clip(collar1 + collar2 + 0.75 * collar_mid, 0.0, 1.0)

    # Slightly thicker silhouette at collar rings.
    collar_sd = staff_d - (pole_half_w + 0.009 * collars)
    pole_mask = np.maximum(pole_mask, smoothstep(0.004, -0.004, collar_sd))

    pole_rgb = np.zeros((n, n, 3), dtype=np.float32)
    if positive:
        # Bright brushed silver-platinum shaft with pale ice-silver collar rings.
        cyl_diff_hi = np.clip(0.68 - 0.34 * cyl_u, 0.36, 1.0)
        pr = 0.64 * cyl_diff_hi + 0.36 * cyl_spec + 0.09 * collars
        pg = 0.70 * cyl_diff_hi + 0.34 * cyl_spec + 0.09 * collars
        pb = 0.80 * cyl_diff_hi + 0.30 * cyl_spec + 0.06 * collars
        edge_line = smoothstep(0.80, 0.97, np.abs(cyl_u))
        pole_rgb[..., 0] = np.clip(pr * (1.0 - 0.22 * edge_line), 0.0, 1.0)
        pole_rgb[..., 1] = np.clip(pg * (1.0 - 0.20 * edge_line), 0.0, 1.0)
        pole_rgb[..., 2] = np.clip(pb * (1.0 - 0.14 * edge_line), 0.0, 1.0)
    else:
        # Dark forged gunmetal staff with sharp pewter highlight and muted-crimson collar rings.
        pr = 0.34 * cyl_diff + 0.52 * cyl_spec
        pg = 0.37 * cyl_diff + 0.54 * cyl_spec
        pb = 0.43 * cyl_diff + 0.58 * cyl_spec
        pr = pr * (1.0 - 0.65 * collars) + 0.76 * 0.65 * collars
        pg = pg * (1.0 - 0.65 * collars) + 0.22 * 0.65 * collars
        pb = pb * (1.0 - 0.65 * collars) + 0.24 * 0.65 * collars
        # Crisp bright steel rim along both shaft edges so it pops against dark UI.
        rim_edge = smoothstep(0.70, 0.95, np.abs(cyl_u))
        pole_rgb[..., 0] = np.clip(pr + 0.28 * rim_edge, 0.0, 1.0)
        pole_rgb[..., 1] = np.clip(pg + 0.30 * rim_edge, 0.0, 1.0)
        pole_rgb[..., 2] = np.clip(pb + 0.34 * rim_edge, 0.0, 1.0)

    canvas = alpha_over(canvas, make_layer(pole_rgb, pole_mask))

    # --- Layer 3: Faceted Spearhead Finial & Base Pommel ---
    finial_mask = smoothstep(0.004, -0.004, finial_sd)
    pommel_mask = smoothstep(0.004, -0.004, pommel_sd)
    cap_mask = np.maximum(finial_mask, pommel_mask)

    # Faceted left-bright / right-shaded split down the finial centerline.
    ca = math.cos(-lean_angle)
    sa = math.sin(-lean_angle)
    flx = (x - finial_cx) * ca - (y - finial_cy) * sa
    fly = (x - finial_cx) * sa + (y - finial_cy) * ca
    facet = smoothstep(0.006, -0.006, flx)
    finial_rim = smoothstep(-0.012, -0.001, finial_sd)

    cap_rgb = np.zeros((n, n, 3), dtype=np.float32)
    if positive:
        fr = 0.72 + 0.28 * facet + 0.12 * finial_rim - 0.10 * np.clip(fly * 6.0, -0.2, 0.4)
        fg = 0.80 + 0.20 * facet + 0.10 * finial_rim - 0.08 * np.clip(fly * 6.0, -0.2, 0.4)
        fb = 0.90 + 0.10 * facet + 0.08 * finial_rim - 0.04 * np.clip(fly * 6.0, -0.2, 0.4)
    else:
        # Gunmetal diamond spearhead with bright steel bevel edge + subtle crimson core ridge.
        fr = 0.42 + 0.36 * facet + 0.22 * finial_rim
        fg = 0.45 + 0.36 * facet + 0.24 * finial_rim
        fb = 0.50 + 0.38 * facet + 0.26 * finial_rim
        center_vein = smoothstep(0.009, 0.002, np.abs(flx)) * smoothstep(0.042, 0.012, np.abs(fly))
        fr = fr * (1.0 - 0.65 * center_vein) + 0.82 * 0.65 * center_vein
        fg = fg * (1.0 - 0.65 * center_vein) + 0.20 * 0.65 * center_vein
        fb = fb * (1.0 - 0.65 * center_vein) + 0.22 * 0.65 * center_vein

    cap_rgb[..., 0] = np.clip(fr, 0.0, 1.0)
    cap_rgb[..., 1] = np.clip(fg, 0.0, 1.0)
    cap_rgb[..., 2] = np.clip(fb, 0.0, 1.0)
    canvas = alpha_over(canvas, make_layer(cap_rgb, cap_mask))

    # Convert to 8-bit straight RGBA and Lanczos downsample 1024 -> 256.
    # Premultiply before downsample to prevent dark/white fringe halos on alpha edges!
    premult = np.zeros_like(canvas)
    premult[..., :3] = canvas[..., :3] * canvas[..., 3:4]
    premult[..., 3] = canvas[..., 3]
    hi = Image.fromarray(np.clip(np.round(premult * 255.0), 0, 255).astype(np.uint8), mode="RGBA")
    lo = hi.resize((OUT_SIZE, OUT_SIZE), Image.Resampling.LANCZOS)
    arr = np.asarray(lo, dtype=np.float32) / 255.0
    a = arr[..., 3:4]
    unpremult = np.zeros_like(arr)
    unpremult[..., :3] = np.where(a > 1e-4, np.clip(arr[..., :3] / np.maximum(a, 1e-4), 0.0, 1.0), 0.0)
    unpremult[..., 3] = np.clip(arr[..., 3], 0.0, 1.0)
    out_u8 = np.clip(np.round(unpremult * 255.0), 0, 255).astype(np.uint8)
    return Image.fromarray(out_u8, mode="RGBA")


def write_tga_32_bgra(img: Image.Image, path: Path) -> None:
    """Write uncompressed 32-bit BGRA bottom-up TGA matching `pack/ui/pr_align_*.tga` (262,188 B)."""
    rgba = np.asarray(img.convert("RGBA"), dtype=np.uint8)
    h, w, _ = rgba.shape
    # Bottom-up row order (descriptor = 8) and BGRA channel order.
    flipped = rgba[::-1, :, :]
    bgra = flipped[:, :, [2, 1, 0, 3]]
    header = struct.pack("<BBBHHBHHHHBB", 0, 0, 2, 0, 0, 0, 0, 0, w, h, 32, 8)
    path.parent.mkdir(parents=True, exist_ok=True)
    with open(path, "wb") as fh:
        fh.write(header)
        fh.write(bgra.tobytes())
        fh.write(TGA_FOOTER)


def build_audit_sheet(pos_img: Image.Image, neg_img: Image.Image, out_path: Path) -> None:
    """Create a macro (256px) + 32px HUD-scale visual audit contact sheet."""
    sheet_w, sheet_h = 960, 620
    sheet = Image.new("RGBA", (sheet_w, sheet_h), (12, 18, 26, 255))
    draw = ImageDraw.Draw(sheet)

    try:
        font_title = ImageFont.truetype("arialbd.ttf", 19)
        font_label = ImageFont.truetype("arial.ttf", 15)
        font_hud = ImageFont.truetype("arialbd.ttf", 16)
    except OSError:
        font_title = ImageFont.load_default()
        font_label = font_title
        font_hud = font_title

    draw.text(
        (24, 18),
        "Project Redemption -- Reputation Flag Icons Audit (Macro 256px & 32px statussummary_p)",
        fill=(220, 236, 248, 255),
        font=font_title,
    )

    # Checkerboard helper for alpha inspection.
    def make_checker(w: int, h: int, cell: int = 16) -> Image.Image:
        c = Image.new("RGBA", (w, h), (38, 44, 52, 255))
        cd = ImageDraw.Draw(c)
        for yy in range(0, h, cell):
            for xx in range(0, w, cell):
                if ((xx // cell) + (yy // cell)) % 2 == 0:
                    cd.rectangle([xx, yy, xx + cell - 1, yy + cell - 1], fill=(56, 64, 74, 255))
        return c

    # Row 1: Macro 256px on dark KOTOR II UI panel + alpha checkerboard preview (128px).
    cards = [
        ("pr_rep_flag_pos (White Flag -- Rep Gained)", pos_img, 24),
        ("pr_rep_flag_neg (Black Flag -- Rep Lost)", neg_img, 472),
    ]
    for title, icon, ox in cards:
        draw.text((ox, 56), title, fill=(185, 220, 242, 255), font=font_label)
        # Dark translucent KOTOR II panel backdrop (#081520)
        panel_bg = Image.new("RGBA", (256, 256), (8, 21, 32, 255))
        panel_bg.alpha_composite(icon)
        sheet.paste(panel_bg, (ox, 82))
        draw.rectangle([ox, 82, ox + 255, 82 + 255], outline=(42, 118, 154, 255), width=2)
        draw.text((ox + 6, 344), "256x256 on KOTOR II dark panel (#081520)", fill=(140, 175, 198, 255), font=font_label)

        # 128px alpha checkerboard check + 64px dark check
        chk = make_checker(128, 128, 12)
        chk.alpha_composite(icon.resize((128, 128), Image.Resampling.LANCZOS))
        sheet.paste(chk, (ox + 272, 82))
        draw.rectangle([ox + 272, 82, ox + 399, 82 + 127], outline=(90, 108, 124, 255), width=1)
        draw.text((ox + 272, 216), "128px alpha", fill=(140, 175, 198, 255), font=font_label)

        # 64px and 32px native previews on #081520
        box64 = Image.new("RGBA", (64, 64), (8, 21, 32, 255))
        box64.alpha_composite(icon.resize((64, 64), Image.Resampling.LANCZOS))
        sheet.paste(box64, (ox + 272, 246))
        draw.rectangle([ox + 272, 246, ox + 335, 309], outline=(42, 118, 154, 255), width=1)
        draw.text((ox + 272, 314), "64px", fill=(140, 175, 198, 255), font=font_label)

        box32 = Image.new("RGBA", (32, 32), (8, 21, 32, 255))
        box32.alpha_composite(icon.resize((32, 32), Image.Resampling.LANCZOS))
        sheet.paste(box32, (ox + 352, 262))
        draw.rectangle([ox + 352, 262, ox + 383, 293], outline=(42, 118, 154, 255), width=1)
        draw.text((ox + 352, 300), "32px", fill=(140, 175, 198, 255), font=font_label)

    # Row 2: Simulated `statussummary_p` modal mockup at true 32x32 px HUD scale (multi-faction stack).
    mx, my, mw, mh = 24, 386, 872, 212
    draw.rectangle([mx, my, mx + mw, my + mh], fill=(7, 19, 29, 255), outline=(46, 152, 194, 255), width=2)
    draw.text(
        (mx + 16, my + 12),
        "Simulated statussummary_p Multi-Faction Stacking (True 32x32 px Icons, Pure-White [1,1,1] Tint)",
        fill=(110, 196, 232, 255),
        font=font_label,
    )
    pos32 = pos_img.resize((32, 32), Image.Resampling.LANCZOS)
    neg32 = neg_img.resize((32, 32), Image.Resampling.LANCZOS)

    sim_rows = [
        (pos32, "Telos Security Force: Rep Gained", (240, 247, 255, 255), 0),
        (pos32, "Ithorian Restoration Project: Rep Gained", (240, 247, 255, 255), 1),
        (neg32, "The Exchange: Rep Lost", (235, 108, 102, 255), 2),
        (neg32, "Czerka Corporation: Rep Lost", (235, 108, 102, 255), 3),
    ]
    for icon32, text, col, idx in sim_rows:
        ry = my + 44 + idx * 38
        # Left column: 1x native 32px
        sheet.alpha_composite(icon32, (mx + 22, ry))
        draw.text((mx + 66, ry + 7), text, fill=col, font=font_hud)
        # Right column: 1.5x scaled (48px at 1440p/4K gui_scale=1.5)
        if idx < 2:
            i48 = (pos_img if idx == 0 else neg_img).resize((48, 48), Image.Resampling.LANCZOS)
            ry2 = my + 52 + idx * 66
            sheet.alpha_composite(i48, (mx + 470, ry2))
            lbl2 = "Galactic Republic: Rep Gained (48px)" if idx == 0 else "G0-T0's Shadow Network: Rep Lost (48px)"
            c2 = (240, 247, 255, 255) if idx == 0 else (235, 108, 102, 255)
            draw.text((mx + 530, ry2 + 14), lbl2, fill=c2, font=font_hud)

    out_path.parent.mkdir(parents=True, exist_ok=True)
    sheet.save(out_path, format="PNG")


def main() -> None:
    parser = argparse.ArgumentParser(description="Build stylized KOTOR II Reputation Flag UI icons.")
    parser.add_argument(
        "--out-dir",
        type=Path,
        default=Path(__file__).resolve().parents[2] / "pack" / "ui",
        help="Destination directory for pr_rep_flag_{pos,neg}.{png,tga}",
    )
    parser.add_argument(
        "--audit-sheet",
        type=Path,
        default=None,
        help="Optional PNG path for macro + 32px visual audit contact sheet.",
    )
    args = parser.parse_args()

    pos_img = render_flag_icon(positive=True)
    neg_img = render_flag_icon(positive=False)

    args.out_dir.mkdir(parents=True, exist_ok=True)
    for stem, img in [("pr_rep_flag_pos", pos_img), ("pr_rep_flag_neg", neg_img)]:
        png_path = args.out_dir / f"{stem}.png"
        tga_path = args.out_dir / f"{stem}.tga"
        img.save(png_path, format="PNG")
        write_tga_32_bgra(img, tga_path)
        print(f"wrote {png_path} ({png_path.stat().st_size} B) and {tga_path} ({tga_path.stat().st_size} B)")

    if args.audit_sheet is not None:
        build_audit_sheet(pos_img, neg_img, args.audit_sheet)
        print(f"wrote audit sheet {args.audit_sheet} ({args.audit_sheet.stat().st_size} B)")


if __name__ == "__main__":
    main()
