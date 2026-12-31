"""
Project Redemption — High-Craft 3951 BBY Telos Citadel Atrium Botanical Trees
(`tools/assets/build_telos_atrium_trees.py`, Blender 4.5, `odyssey_z_up = true`)

Clean-room museum-grade replacements for room-baked low-poly courtyard trees across
Citadel Station (`203tell`, `204telc`, `220telf`, `221tela`) mounted via declarative
`[[room_replacements]]` in `pack/env_models.toml`:
  1. `pr_tel_atrium_tree_a.glb` — Upscaled tall fluted silver-ash Ithorian *Bafforr*-lineage
     grove tree (`H ~ 4.9 m`, `Z = [-0.22, +4.70]`, `canopy R ~ 2.75 m`) replacing
     vanilla `TreeA01/05/07` + `TreeB01/05/07`.
  2. `pr_tel_atrium_tree_b.glb` — Upscaled sculptural warm-barked Onderon/Dantooine
     ornamental cedar-*blba* tree (`H ~ 4.0 m`, `Z = [-0.22, +3.80]`, `canopy R ~ 2.0 m`)
     replacing vanilla `TreeA04/06/08/09/10` + `TreeB04/06/08/09/10`.

Features:
  - Gnarled organic moss-crusted fluted trunks, flared buttress roots gripping below soil Z=0,
    and recursive curved primary limbs & secondary boughs (closed-manifold PBR bark).
  - Crisp **1024x1024 RGBA procedural alpha-cutout compound twig-and-leaflet spray atlases**
    (`alphaMode = "MASK"`, `alphaCutoff = 0.45`, `doubleSided = true`, 14-pass alpha-bleed
    RGB dilation for zero dark mipmap halos, matching veined normal + matte ORM maps).
  - Curved, subtly cambered multi-segment 3D branch-spray cards (`12 tris` per card,
    `22-30` individual pointed leaflets per spray, 0% inverted UVs, lean ~3.5k-4.5k tris total!).

Usage:
  blender --background -t 4 --python tools/assets/build_telos_atrium_trees.py
"""
from __future__ import annotations

import math
import random
import sys
import tempfile
from pathlib import Path

import bmesh
import bpy
import numpy as np
from mathutils import Vector

SCRIPT_DIR = Path(__file__).resolve().parent
REPO_ROOT = SCRIPT_DIR.parent.parent
if str(SCRIPT_DIR) not in sys.path:
    sys.path.insert(0, str(SCRIPT_DIR))

from build_env_pbr_lib import (
    _merge_sub,
    add_curved_foliage_card,
    brushed_noise,
    clear_scene,
    dilate_cutout_rgb,
    ensure_positive_uvs,
    export_odyssey_glb,
    fbm,
    height_to_normal,
    make_mesh_obj,
    make_pbr_mat,
)


# ==============================================================================
# 1. PROCEDURAL 1024x1024 ALPHA-CUTOUT BOTANICAL BRANCH-SPRAY RASTERIZER
# ==============================================================================

def _paint_twig_segment(
    rgb: np.ndarray,
    alpha: np.ndarray,
    hbuf: np.ndarray,
    ao_buf: np.ndarray,
    rough_buf: np.ndarray,
    p0: tuple[float, float],
    p1: tuple[float, float],
    p_ctrl: tuple[float, float],
    r0: float,
    r1: float,
    col_dark: tuple[float, float, float],
    col_light: tuple[float, float, float],
    z_layer: float,
) -> list[tuple[float, float, float]]:
    """
    Rasterizes a smooth tapered quadratic woody twig into 1024x1024 buffers and returns
    sampled (x, y, tangent_angle_rad) waypoints along the curve for leaflet/sub-twig attachment.
    Coordinates are pixel space (x right, y down; base near y=1016, tip upward toward y=40).
    """
    H, W = alpha.shape
    n_seg = 14
    ts = np.linspace(0.0, 1.0, n_seg + 1, dtype=np.float32)
    om = 1.0 - ts
    cx = om * om * p0[0] + 2.0 * om * ts * p_ctrl[0] + ts * ts * p1[0]
    cy = om * om * p0[1] + 2.0 * om * ts * p_ctrl[1] + ts * ts * p1[1]

    pad = max(r0, r1) + 4.0
    bx0 = max(2, int(math.floor(float(cx.min()) - pad)))
    bx1 = min(W - 2, int(math.ceil(float(cx.max()) + pad)))
    by0 = max(2, int(math.floor(float(cy.min()) - pad)))
    by1 = min(H - 2, int(math.ceil(float(cy.max()) + pad)))
    if bx1 > bx0 and by1 > by0:
        ys = np.arange(by0, by1, dtype=np.float32)
        xs = np.arange(bx0, bx1, dtype=np.float32)
        yy, xx = np.meshgrid(ys, xs, indexing="ij")

        best_d2 = np.full(xx.shape, 1e9, dtype=np.float32)
        best_t = np.zeros(xx.shape, dtype=np.float32)
        best_side = np.zeros(xx.shape, dtype=np.float32)
        for i in range(n_seg):
            ax, ay = float(cx[i]), float(cy[i])
            sx, sy = float(cx[i + 1]) - ax, float(cy[i + 1]) - ay
            l2 = sx * sx + sy * sy + 1e-6
            u = np.clip(((xx - ax) * sx + (yy - ay) * sy) / l2, 0.0, 1.0)
            ex = xx - (ax + sx * u)
            ey = yy - (ay + sy * u)
            d2 = ex * ex + ey * ey
            better = d2 < best_d2
            best_d2 = np.where(better, d2, best_d2)
            best_t = np.where(better, float(ts[i]) + u * float(ts[i + 1] - ts[i]), best_t)
            best_side = np.where(better, np.sign(ex * sy - ey * sx), best_side)

        dist = np.sqrt(best_d2)
        rad = r0 * (1.0 - best_t) + r1 * best_t
        inside = dist <= rad + 1.2
        if np.any(inside):
            cov = np.clip((rad - dist) / 1.35 + 0.5, 0.0, 1.0)
            u_cyl = np.clip(dist / np.maximum(rad, 0.5), 0.0, 1.0)
            cyl_h = np.sqrt(np.clip(1.0 - u_cyl * u_cyl, 0.0, 1.0))
            shade = 0.72 + 0.28 * cyl_h + 0.10 * best_side * (1.0 - u_cyl * 0.5)
            c0 = np.array(col_dark, dtype=np.float32)
            c1 = np.array(col_light, dtype=np.float32)
            col = (c0[None, None, :] * (1.0 - cyl_h[:, :, None]) + c1[None, None, :] * cyl_h[:, :, None]) * shade[:, :, None]
            twig_h = z_layer + 0.12 * cyl_h
            a_u8 = np.clip(cov * 255.0, 0.0, 255.0).astype(np.uint8)

            cur_a = alpha[by0:by1, bx0:bx1]
            cur_h = hbuf[by0:by1, bx0:bx1]
            write_m = inside & ((twig_h >= cur_h - 0.02) | (cur_a < 128))
            eff = np.where(cur_a < 16, np.where(write_m, 1.0, 0.0), np.where(write_m, cov, 0.0))
            rgb[by0:by1, bx0:bx1] = rgb[by0:by1, bx0:bx1] * (1.0 - eff[:, :, None]) + col * eff[:, :, None]
            alpha[by0:by1, bx0:bx1] = np.maximum(cur_a, np.where(write_m, a_u8, 0)).astype(np.uint8)
            hbuf[by0:by1, bx0:bx1] = np.where(write_m & (a_u8 > 96), twig_h, cur_h)
            ao_buf[by0:by1, bx0:bx1] = np.where(write_m & (a_u8 > 96), 0.64 + 0.18 * best_t, ao_buf[by0:by1, bx0:bx1])
            rough_buf[by0:by1, bx0:bx1] = np.where(write_m & (a_u8 > 96), 0.88, rough_buf[by0:by1, bx0:bx1])

    # Return analytical curve points + tangent angles (measured from -Y upward, clockwise +X)
    pts: list[tuple[float, float, float]] = []
    for k in range(len(ts)):
        t = float(ts[k])
        tx = 2.0 * (1.0 - t) * (p_ctrl[0] - p0[0]) + 2.0 * t * (p1[0] - p_ctrl[0])
        ty = 2.0 * (1.0 - t) * (p_ctrl[1] - p0[1]) + 2.0 * t * (p1[1] - p_ctrl[1])
        ang = math.atan2(tx, -ty)
        pts.append((float(cx[k]), float(cy[k]), ang))
    return pts


def _paint_botanical_leaflet(
    rgb: np.ndarray,
    alpha: np.ndarray,
    hbuf: np.ndarray,
    ao_buf: np.ndarray,
    rough_buf: np.ndarray,
    x0: float,
    y0: float,
    length: float,
    angle_rad: float,
    bend: float,
    half_w_max: float,
    col_base: tuple[float, float, float],
    col_tip: tuple[float, float, float],
    col_vein: tuple[float, float, float],
    z_layer: float,
    shape_power: float = 0.72,
    serration: float = 0.06,
    rough_base: float = 0.76,
    petiole_len: float = 12.0,
    stem_col: tuple[float, float, float] = (0.28, 0.25, 0.20),
) -> None:
    """
    Renders a single crisp high-resolution pointed botanical leaflet with slender petiole,
    raised central midrib, angled lateral venation, optional delicate serration, and soft
    contact shadow onto lower overlapping leaves!
    """
    H, W = alpha.shape
    # Small petiole connecting leaf cleanly onto twig
    sx_dir = math.sin(angle_rad)
    sy_dir = -math.cos(angle_rad)
    lx0 = x0 + sx_dir * petiole_len
    ly0 = y0 + sy_dir * petiole_len
    if petiole_len > 2.0:
        _paint_twig_segment(
            rgb, alpha, hbuf, ao_buf, rough_buf,
            (x0, y0), (lx0 + sx_dir * 4.0, ly0 + sy_dir * 4.0),
            (x0 + sx_dir * petiole_len * 0.5, y0 + sy_dir * petiole_len * 0.5),
            2.4, 1.7, stem_col, col_base, z_layer - 0.015,
        )

    dx = sx_dir * length
    dy = sy_dir * length
    px = -dy * bend
    py = dx * bend
    n_seg = 12
    ts = np.linspace(0.0, 1.0, n_seg + 1, dtype=np.float32)
    cx = lx0 + dx * ts + px * (ts * ts)
    cy = ly0 + dy * ts + py * (ts * ts)

    pad = half_w_max + 8.0
    bx0 = max(3, int(math.floor(float(cx.min()) - pad)))
    bx1 = min(W - 3, int(math.ceil(float(cx.max()) + pad)))
    by0 = max(3, int(math.floor(float(cy.min()) - pad)))
    by1 = min(H - 3, int(math.ceil(float(cy.max()) + pad)))
    if bx1 <= bx0 or by1 <= by0:
        return

    ys = np.arange(by0, by1, dtype=np.float32)
    xs = np.arange(bx0, bx1, dtype=np.float32)
    yy, xx = np.meshgrid(ys, xs, indexing="ij")

    best_d2 = np.full(xx.shape, 1e9, dtype=np.float32)
    best_t = np.zeros(xx.shape, dtype=np.float32)
    best_side = np.zeros(xx.shape, dtype=np.float32)
    for i in range(n_seg):
        ax, ay = float(cx[i]), float(cy[i])
        sx, sy = float(cx[i + 1]) - ax, float(cy[i + 1]) - ay
        l2 = sx * sx + sy * sy + 1e-6
        u = np.clip(((xx - ax) * sx + (yy - ay) * sy) / l2, 0.0, 1.0)
        ex = xx - (ax + sx * u)
        ey = yy - (ay + sy * u)
        d2 = ex * ex + ey * ey
        better = d2 < best_d2
        best_d2 = np.where(better, d2, best_d2)
        best_t = np.where(better, float(ts[i]) + u * float(ts[i + 1] - ts[i]), best_t)
        best_side = np.where(better, np.sign(ex * sy - ey * sx), best_side)

    dist = np.sqrt(best_d2)
    # Natural botanical lanceolate/ovate leaf envelope: crisp pointed tip & tapered base
    env = np.sin(np.clip(best_t, 0.0, 1.0) ** shape_power * math.pi)
    tip_taper = np.clip((1.0 - best_t) * 3.2, 0.0, 1.0) ** 0.55
    serr = 1.0 + serration * np.sin(best_t * math.tau * 9.0) * np.clip(best_t * 3.0, 0.0, 1.0) * np.clip((1.0 - best_t) * 3.0, 0.0, 1.0)
    hw = np.maximum(0.8, half_w_max * env * tip_taper * serr)

    # Subtle contact drop shadow onto lower already-painted leaves
    sh_mask = (dist <= hw + 5.0) & (dist > hw - 1.0)
    cur_a = alpha[by0:by1, bx0:bx1]
    cur_h = hbuf[by0:by1, bx0:bx1]
    cast_sh = sh_mask & (cur_a > 140) & (cur_h < z_layer - 0.02)
    if np.any(cast_sh):
        rgb[by0:by1, bx0:bx1] = np.where(cast_sh[:, :, None], rgb[by0:by1, bx0:bx1] * 0.80, rgb[by0:by1, bx0:bx1])
        ao_buf[by0:by1, bx0:bx1] = np.where(cast_sh, ao_buf[by0:by1, bx0:bx1] * 0.82, ao_buf[by0:by1, bx0:bx1])

    inside = dist <= hw + 1.2
    if not np.any(inside):
        return

    cov = np.clip((hw - dist) / 1.45 + 0.5, 0.0, 1.0)
    a_u8 = np.clip(cov * 255.0, 0.0, 255.0).astype(np.uint8)
    u_lat = np.clip(dist / np.maximum(hw, 0.5), 0.0, 1.0)

    # Raised central midrib + angled lateral veins
    midrib = np.exp(-((u_lat * 7.5) ** 2)) * (1.0 - best_t * 0.35)
    lat_phase = (best_t * 10.5 - u_lat * 2.2) % 1.0
    lat_vein = np.exp(-(((lat_phase - 0.5) * 14.0) ** 2)) * (1.0 - u_lat * 0.80) * np.clip(best_t * 3.5, 0.0, 1.0)
    vein = np.clip(midrib * 0.90 + lat_vein * 0.48, 0.0, 1.0)

    # Gentle natural leaf fold across midrib (one half catches slightly warmer light)
    fold = 0.92 + 0.10 * best_side * (1.0 - u_lat * 0.45)
    base_sh = 0.80 + 0.24 * np.clip(best_t * 1.4, 0.0, 1.0)
    grad = np.clip(best_t ** 0.85, 0.0, 1.0)

    c0 = np.array(col_base, dtype=np.float32)
    c1 = np.array(col_tip, dtype=np.float32)
    cv = np.array(col_vein, dtype=np.float32)
    l_rgb = (c0[None, None, :] * (1.0 - grad[:, :, None]) + c1[None, None, :] * grad[:, :, None]) * (fold * base_sh)[:, :, None]
    l_rgb = l_rgb * (1.0 - vein[:, :, None] * 0.38) + cv[None, None, :] * (vein[:, :, None] * 0.38)
    # Subtle pillowed height + vein ridge
    l_h = z_layer + 0.07 * (1.0 - u_lat * u_lat) + 0.055 * vein + 0.025 * best_t
    l_ao = np.clip(0.76 + 0.22 * best_t - 0.08 * (1.0 - u_lat), 0.55, 1.0)
    l_rough = np.clip(rough_base + 0.06 * (1.0 - best_t) - 0.05 * vein, 0.65, 0.90)

    write_m = inside & ((l_h >= cur_h - 0.012) | (cur_a < 128))
    if not np.any(write_m):
        return
    eff = np.where(cur_a < 16, np.where(write_m, 1.0, 0.0), np.where(write_m, cov, 0.0))
    rgb[by0:by1, bx0:bx1] = rgb[by0:by1, bx0:bx1] * (1.0 - eff[:, :, None]) + l_rgb * eff[:, :, None]
    alpha[by0:by1, bx0:bx1] = np.maximum(cur_a, np.where(write_m, a_u8, 0)).astype(np.uint8)
    hbuf[by0:by1, bx0:bx1] = np.where(write_m & (a_u8 > 96), l_h, cur_h)
    ao_buf[by0:by1, bx0:bx1] = np.where(write_m & (a_u8 > 96), l_ao, ao_buf[by0:by1, bx0:bx1])
    rough_buf[by0:by1, bx0:bx1] = np.where(write_m & (a_u8 > 96), l_rough, rough_buf[by0:by1, bx0:bx1])


def _paint_blossom_floret(
    rgb: np.ndarray,
    alpha: np.ndarray,
    hbuf: np.ndarray,
    ao_buf: np.ndarray,
    rough_buf: np.ndarray,
    cx: float,
    cy: float,
    radius: float,
    rot_rad: float,
    col_outer: tuple[float, float, float],
    col_inner: tuple[float, float, float],
    col_center: tuple[float, float, float],
    z_layer: float,
    n_petals: int = 5,
) -> None:
    """Crisp 5-petal Dantooine/Onderon warm amber blba blossom painted onto spray twigs."""
    H, W = alpha.shape
    pad = int(math.ceil(radius + 3.0))
    bx0, bx1 = max(2, int(cx - pad)), min(W - 2, int(cx + pad))
    by0, by1 = max(2, int(cy - pad)), min(H - 2, int(cy + pad))
    if bx1 <= bx0 or by1 <= by0:
        return
    yy, xx = np.meshgrid(np.arange(by0, by1, dtype=np.float32), np.arange(bx0, bx1, dtype=np.float32), indexing="ij")
    dx, dy = xx - cx, yy - cy
    r = np.sqrt(dx * dx + dy * dy)
    ang = np.arctan2(dy, dx) - rot_rad
    pw = np.power(np.clip(0.5 + 0.5 * np.cos(ang * n_petals), 0.0, 1.0), 0.62)
    r_lim = radius * (0.28 + 0.72 * pw)
    inside = r <= r_lim + 1.2
    if not np.any(inside):
        return
    cov = np.clip((r_lim - r) / 1.4 + 0.5, 0.0, 1.0)
    a_u8 = np.clip(cov * 255.0, 0.0, 255.0).astype(np.uint8)
    rn = np.clip(r / max(radius, 1.0), 0.0, 1.0)
    core = np.exp(-((rn / 0.26) ** 2))
    c_out = np.array(col_outer, dtype=np.float32)
    c_in = np.array(col_inner, dtype=np.float32)
    c_ct = np.array(col_center, dtype=np.float32)
    col = c_in[None, None, :] * (1.0 - rn[:, :, None]) + c_out[None, None, :] * rn[:, :, None]
    col = col * (1.0 - core[:, :, None]) + c_ct[None, None, :] * core[:, :, None]

    cur_a = alpha[by0:by1, bx0:bx1]
    eff = np.where(cur_a < 16, np.where(inside, 1.0, 0.0), np.where(inside, cov, 0.0))
    rgb[by0:by1, bx0:bx1] = rgb[by0:by1, bx0:bx1] * (1.0 - eff[:, :, None]) + col * eff[:, :, None]
    alpha[by0:by1, bx0:bx1] = np.maximum(cur_a, np.where(inside, a_u8, 0)).astype(np.uint8)
    hbuf[by0:by1, bx0:bx1] = np.where(inside & (a_u8 > 96), z_layer + 0.06 * (1.0 - rn), hbuf[by0:by1, bx0:bx1])
    ao_buf[by0:by1, bx0:bx1] = np.where(inside & (a_u8 > 96), 0.94, ao_buf[by0:by1, bx0:bx1])
    rough_buf[by0:by1, bx0:bx1] = np.where(inside & (a_u8 > 96), 0.72, rough_buf[by0:by1, bx0:bx1])


def _build_branch_spray_atlas(
    seed: int,
    bark_dark: tuple[float, float, float],
    bark_light: tuple[float, float, float],
    leaf_deep: tuple[float, float, float],
    leaf_mid: tuple[float, float, float],
    leaf_vein: tuple[float, float, float],
    style: str = "bafforr",
    rough_base: float = 0.76,
    add_blossoms: bool = False,
) -> dict:
    """
    Synthesizes a crisp 1024x1024 RGBA compound woody twig + 24-30 individual pointed leaflets
    spray atlas (`alphaMode="MASK"`, `alphaCutoff=0.45`, `doubleSided=True`, 14-pass alpha-bleed
    dilation, matching normal & ORM maps, strictly bloom-safe albedo <= 0.68).
    """
    S = 1024
    rng = random.Random(seed)
    rgb = np.zeros((S, S, 3), dtype=np.float32)
    alpha = np.zeros((S, S), dtype=np.uint8)
    hbuf = np.zeros((S, S), dtype=np.float32)
    ao_buf = np.full((S, S), 0.85, dtype=np.float32)
    rough_buf = np.full((S, S), rough_base, dtype=np.float32)

    def jitter_col(c: tuple[float, float, float], amt: float = 0.08) -> tuple[float, float, float]:
        f = 1.0 + rng.uniform(-amt, amt)
        return (
            float(np.clip(c[0] * f, 0.03, 0.66)),
            float(np.clip(c[1] * f, 0.04, 0.68)),
            float(np.clip(c[2] * f, 0.03, 0.64)),
        )

    # 1. Central slender woody branch rising from bottom-center (x=512, y=1018) to near top (y=95)
    sway = rng.uniform(-42.0, 42.0)
    main_pts = _paint_twig_segment(
        rgb, alpha, hbuf, ao_buf, rough_buf,
        p0=(512.0, 1018.0),
        p1=(512.0 + sway * 0.55, 118.0),
        p_ctrl=(512.0 + sway, 560.0),
        r0=13.0, r1=3.2,
        col_dark=bark_dark, col_light=bark_light, z_layer=0.22,
    )

    # 2. 6 alternating lateral sub-twigs branching gracefully outward to fill the spray silhouette
    sub_twig_specs = [
        # (main_idx, side, len_px, spread_ang, bend_px)
        (3, -1.0, 330.0, 0.82, -35.0),
        (4, +1.0, 340.0, 0.80, +35.0),
        (6, -1.0, 345.0, 0.72, -30.0),
        (7, +1.0, 335.0, 0.70, +30.0),
        (9, -1.0, 270.0, 0.60, -22.0),
        (10, +1.0, 260.0, 0.58, +22.0),
    ]

    is_bafforr = (style == "bafforr")
    leaf_len_base = 178.0 if is_bafforr else 132.0
    leaf_hw_base = 34.0 if is_bafforr else 38.0
    shape_pow = 0.68 if is_bafforr else 0.78
    serr = 0.05 if is_bafforr else 0.08

    blossom_anchors: list[tuple[float, float]] = []

    for tw_i, (m_idx, side, tw_len, sp_ang, tw_bend) in enumerate(sub_twig_specs):
        mx, my, mang = main_pts[m_idx]
        ang = mang + side * sp_ang + rng.uniform(-0.08, 0.08)
        ex = mx + math.sin(ang) * tw_len
        ey = my - math.cos(ang) * tw_len
        # Keep strictly inside canvas margin so zero leaflets clip at texture border!
        ex = max(130.0, min(S - 130.0, ex))
        ey = max(110.0, min(S - 150.0, ey))
        cx = 0.5 * (mx + ex) + tw_bend
        cy = 0.5 * (my + ey) - 18.0
        sub_pts = _paint_twig_segment(
            rgb, alpha, hbuf, ao_buf, rough_buf,
            p0=(mx, my), p1=(ex, ey), p_ctrl=(cx, cy),
            r0=6.2 - tw_i * 0.4, r1=2.2,
            col_dark=bark_dark, col_light=bark_light, z_layer=0.26 + tw_i * 0.01,
        )

        # Paint 4-5 distinct pointed individual leaflets per sub-twig (2 paired + 1 terminal!)
        attach_slots = [4, 7, 10, 13] if is_bafforr else [3, 6, 9, 12, 14]
        for slot_k, sp_idx in enumerate(attach_slots):
            sx, sy, sang = sub_pts[min(sp_idx, len(sub_pts) - 1)]
            is_term = (slot_k == len(attach_slots) - 1)
            if is_term:
                l_ang = sang + rng.uniform(-0.14, 0.14)
                l_len = leaf_len_base * rng.uniform(0.84, 1.04)
                l_hw = leaf_hw_base * rng.uniform(0.84, 1.04)
                _paint_botanical_leaflet(
                    rgb, alpha, hbuf, ao_buf, rough_buf,
                    sx, sy, l_len, l_ang, bend=side * rng.uniform(0.06, 0.16),
                    half_w_max=l_hw,
                    col_base=jitter_col(leaf_deep, 0.11),
                    col_tip=jitter_col(leaf_mid, 0.11),
                    col_vein=leaf_vein,
                    z_layer=0.48 + tw_i * 0.04 + slot_k * 0.025,
                    shape_power=shape_pow, serration=serr, rough_base=rough_base,
                    petiole_len=10.0, stem_col=bark_light,
                )
                blossom_anchors.append((sx + math.sin(l_ang) * 35.0, sy - math.cos(l_ang) * 35.0))
            else:
                # Alternating sides along the sub-twig so every leaflet has crisp breathing room!
                l_side = side if (slot_k % 2 == 0) else -side
                l_ang = sang + l_side * rng.uniform(0.56, 0.88)
                l_len = leaf_len_base * rng.uniform(0.76, 1.08) * (0.95 - 0.06 * slot_k)
                l_hw = leaf_hw_base * rng.uniform(0.82, 1.08)
                _paint_botanical_leaflet(
                    rgb, alpha, hbuf, ao_buf, rough_buf,
                    sx, sy, l_len, l_ang, bend=l_side * rng.uniform(0.08, 0.18),
                    half_w_max=l_hw,
                    col_base=jitter_col(leaf_deep, 0.12),
                    col_tip=jitter_col(leaf_mid, 0.12),
                    col_vein=leaf_vein,
                    z_layer=0.38 + tw_i * 0.04 + slot_k * 0.03,
                    shape_power=shape_pow, serration=serr, rough_base=rough_base,
                    petiole_len=12.0, stem_col=bark_light,
                )
                # Add subtle opposite companion leaflet on inner/mid slots for lush 26-30 leaflet fullness!
                if slot_k in (1, 2):
                    o_ang = sang - l_side * rng.uniform(0.62, 0.92)
                    _paint_botanical_leaflet(
                        rgb, alpha, hbuf, ao_buf, rough_buf,
                        sx, sy, l_len * 0.86, o_ang, bend=-l_side * rng.uniform(0.06, 0.15),
                        half_w_max=l_hw * 0.88,
                        col_base=jitter_col(leaf_deep, 0.12),
                        col_tip=jitter_col(leaf_mid, 0.12),
                        col_vein=leaf_vein,
                        z_layer=0.35 + tw_i * 0.04 + slot_k * 0.03,
                        shape_power=shape_pow, serration=serr, rough_base=rough_base,
                        petiole_len=11.0, stem_col=bark_light,
                    )

    # 3. Crown leaflets directly along upper main stem + terminal crown apex!
    for m_slot, side_l in [(5, +1.0), (8, -1.0), (11, +1.0), (12, -1.0), (13, +1.0), (14, 0.0)]:
        mx, my, mang = main_pts[m_slot]
        l_ang = mang + (side_l * rng.uniform(0.42, 0.72) if side_l != 0.0 else rng.uniform(-0.12, 0.12))
        l_len = leaf_len_base * (0.94 if side_l == 0.0 else rng.uniform(0.78, 1.02))
        l_hw = leaf_hw_base * rng.uniform(0.84, 1.04)
        _paint_botanical_leaflet(
            rgb, alpha, hbuf, ao_buf, rough_buf,
            mx, my, l_len, l_ang, bend=side_l * 0.12,
            half_w_max=l_hw,
            col_base=jitter_col(leaf_deep, 0.10),
            col_tip=jitter_col(leaf_mid, 0.10),
            col_vein=leaf_vein,
            z_layer=0.72 + (m_slot - 5) * 0.025,
            shape_power=shape_pow, serration=serr, rough_base=rough_base,
            petiole_len=10.0, stem_col=bark_light,
        )
        if m_slot >= 11:
            blossom_anchors.append((mx + math.sin(l_ang) * 28.0, my - math.cos(l_ang) * 28.0))

    # 4. Optional Dantooine/Onderon warm amber blba blossoms nestled on sunlit twig tips
    if add_blossoms:
        for bi, (bx, by) in enumerate(blossom_anchors[:9]):
            _paint_blossom_floret(
                rgb, alpha, hbuf, ao_buf, rough_buf,
                bx + rng.uniform(-16, 16), by + rng.uniform(-16, 16),
                radius=rng.uniform(28.0, 42.0),
                rot_rad=rng.uniform(0.0, math.tau),
                col_outer=(0.56, 0.34, 0.13),
                col_inner=(0.66, 0.48, 0.19),
                col_center=(0.68, 0.56, 0.24),
                z_layer=0.92 + bi * 0.005,
                n_petals=5,
            )

    # 5. Subtle organic chlorophyll micro-grain over opaque pixels (zero flat plastic!)
    grain = fbm(S, S, seed + 131, 4) - 0.5
    rgb = np.clip(rgb + grain[:, :, None] * 0.045, 0.02, 0.68)

    # 6. Compute crisp veined normal map (neutral flat blue outside alpha + 3px edge bleed!)
    nrm_raw = height_to_normal(np.clip(hbuf, 0.0, 1.0), strength=3.6)
    nrm_dil = dilate_cutout_rgb(nrm_raw, alpha, passes=4)
    # Keep far transparent background flat (0.5, 0.5, 1.0) for super-compact PNG compression
    valid_n = alpha > 8
    near_n = valid_n.copy()
    for _ in range(3):
        near_n = (
            near_n
            | np.roll(near_n, 1, axis=0) | np.roll(near_n, -1, axis=0)
            | np.roll(near_n, 1, axis=1) | np.roll(near_n, -1, axis=1)
        )
    flat_n = np.array([0.5, 0.5, 1.0], dtype=np.float32)
    nrm = np.where(near_n[:, :, None], nrm_dil, flat_n[None, None, :])

    # 7. 14-pass alpha-bleed RGB dilation for zero dark mipmap fringes!
    rgb_dil = dilate_cutout_rgb(rgb, alpha, passes=14)
    alb = np.dstack([
        np.clip(rgb_dil * 255.0, 0, 255).astype(np.uint8),
        alpha,
    ])

    orm = np.zeros((S, S, 3), dtype=np.uint8)
    orm[:, :, 0] = np.clip(np.where(near_n, ao_buf, 0.85) * 255.0, 0, 255).astype(np.uint8)
    orm[:, :, 1] = np.clip(np.where(near_n, rough_buf, rough_base) * 255.0, 0, 255).astype(np.uint8)
    orm[:, :, 2] = 0  # Strictly zero metallic!

    return dict(
        albedo=alb,
        normal=np.clip(nrm * 255.0, 0, 255).astype(np.uint8),
        orm=orm,
        alpha_mode="MASK",
        alpha_cutoff=0.45,
        double_sided=True,
    )


# ==============================================================================
# 2. CLEAN-ROOM MATTE ORGANIC BOTANICAL PBR MATERIAL CACHE
# ==============================================================================

class TelosTreeMaterialCache:
    """Procedural organic bark, moss, and 1024px alpha-cutout twig-and-leaflet PBR materials."""

    def __init__(self, tmp_dir: Path):
        self.tmp_dir = tmp_dir
        self._specs: dict[str, dict] = {}
        self._mats: dict[str, bpy.types.Material] = {}
        self._build_specs()

    def reset_for_scene(self) -> None:
        self._mats.clear()

    def get(self, key: str) -> bpy.types.Material:
        if key not in self._mats:
            self._mats[key] = make_pbr_mat(f"pr_tel_tree_{key}", self.tmp_dir, **self._specs[key])
        return self._mats[key]

    def _make_bark_spec(
        self,
        seed: int,
        base_rgb: tuple[float, float, float],
        ridge_rgb: tuple[float, float, float],
        moss_rgb: tuple[float, float, float],
        moss_amt: float = 0.22,
    ) -> dict:
        S = 512
        yy, xx = np.mgrid[0:S, 0:S].astype(np.float32) / S
        n1 = fbm(S, S, seed, 5)
        n2 = fbm(S, S, seed + 19, 4)
        warp_x = xx + 0.065 * (n1 - 0.5)
        furrows = 0.5 + 0.5 * np.sin(warp_x * math.tau * 18.0 + n2 * 4.5)
        furrows_fine = 0.5 + 0.5 * np.sin(warp_x * math.tau * 42.0 + n1 * 6.0)
        crevice = np.clip(1.0 - (furrows * 0.72 + furrows_fine * 0.28), 0.0, 1.0) ** 1.6
        grain = brushed_noise(S, S, seed + 37, horiz=False)

        h = np.clip(0.56 - 0.34 * crevice + 0.10 * grain + 0.08 * n2, 0.05, 0.98)
        moss_mask = np.clip((n2 - 0.56) * 3.8, 0.0, 1.0) * moss_amt

        alb = np.zeros((S, S, 3), dtype=np.float32)
        for c in range(3):
            bcol = base_rgb[c] * (0.68 + 0.44 * (1.0 - crevice)) + (ridge_rgb[c] - base_rgb[c]) * (1.0 - crevice) * 0.45
            bcol = bcol * (0.88 + 0.22 * grain) * (1.0 - 0.45 * crevice)
            bcol = bcol * (1.0 - moss_mask) + moss_rgb[c] * moss_mask
            alb[:, :, c] = np.clip(bcol, 0.04, 0.68)

        orm = np.zeros((S, S, 3), dtype=np.float32)
        orm[:, :, 0] = np.clip(0.95 - 0.52 * crevice, 0.32, 1.0)
        orm[:, :, 1] = np.clip(0.84 + 0.10 * crevice - 0.06 * grain, 0.74, 0.96)
        orm[:, :, 2] = 0.0

        return dict(
            albedo=np.clip(alb * 255.0, 0, 255).astype(np.uint8),
            normal=height_to_normal(h, strength=4.2),
            orm=np.clip(orm * 255.0, 0, 255).astype(np.uint8),
        )

    def _build_specs(self) -> None:
        # Tree A: Sacred Ithorian Bafforr-lineage fluted silver-ash bark + 1024px alpha-cutout branch sprays
        self._specs["bark_bafforr"] = self._make_bark_spec(
            seed=901,
            base_rgb=(0.35, 0.32, 0.28),
            ridge_rgb=(0.48, 0.45, 0.40),
            moss_rgb=(0.18, 0.26, 0.15),
            moss_amt=0.30,
        )
        self._specs["leaf_bafforr_deep"] = _build_branch_spray_atlas(
            seed=911,
            bark_dark=(0.24, 0.22, 0.19),
            bark_light=(0.38, 0.35, 0.30),
            leaf_deep=(0.10, 0.21, 0.12),
            leaf_mid=(0.20, 0.34, 0.19),
            leaf_vein=(0.35, 0.46, 0.29),
            style="bafforr",
            rough_base=0.78,
        )
        self._specs["leaf_bafforr_tip"] = _build_branch_spray_atlas(
            seed=919,
            bark_dark=(0.28, 0.25, 0.22),
            bark_light=(0.42, 0.39, 0.34),
            leaf_deep=(0.18, 0.31, 0.18),
            leaf_mid=(0.33, 0.45, 0.27),
            leaf_vein=(0.49, 0.56, 0.37),
            style="bafforr",
            rough_base=0.74,
        )

        # Tree B: Onderon/Dantooine warm cinnamon-umber cedar-blba bark + 1024px alpha-cutout sprays
        self._specs["bark_cedar"] = self._make_bark_spec(
            seed=937,
            base_rgb=(0.31, 0.21, 0.15),
            ridge_rgb=(0.44, 0.31, 0.22),
            moss_rgb=(0.17, 0.25, 0.14),
            moss_amt=0.22,
        )
        self._specs["leaf_blba_deep"] = _build_branch_spray_atlas(
            seed=947,
            bark_dark=(0.24, 0.15, 0.10),
            bark_light=(0.37, 0.25, 0.17),
            leaf_deep=(0.09, 0.22, 0.12),
            leaf_mid=(0.19, 0.36, 0.19),
            leaf_vein=(0.33, 0.47, 0.26),
            style="blba",
            rough_base=0.76,
        )
        self._specs["leaf_blba_gold"] = _build_branch_spray_atlas(
            seed=953,
            bark_dark=(0.26, 0.17, 0.11),
            bark_light=(0.40, 0.28, 0.18),
            leaf_deep=(0.22, 0.34, 0.16),
            leaf_mid=(0.42, 0.47, 0.21),
            leaf_vein=(0.55, 0.55, 0.29),
            style="blba",
            rough_base=0.73,
            add_blossoms=True,
        )


# ==============================================================================
# 3. ORGANIC FLUTED BARK LIMBS & CURVED ALPHA-MASKED CANOPY SPRAY CLUSTERS
# ==============================================================================

def _add_organic_branch(
    bm: bmesh.types.BMesh,
    pts: list[Vector],
    radii: list[float],
    segs: int = 8,
    flute_amp: float = 0.0,
    flute_freq: int = 5,
    cap_start: bool = True,
    cap_end: bool = True,
) -> None:
    """Sweeps a clean closed-manifold curved organic branch along `pts` with tapered `radii` and optional bark fluting."""
    if len(pts) < 2:
        return
    sub = bmesh.new()
    uv_layer = sub.loops.layers.uv.verify()
    rings: list[list[bmesh.types.BMVert]] = []

    t0 = (pts[1] - pts[0]).normalized()
    ref = Vector((1.0, 0.0, 0.0)) if abs(t0.x) < 0.85 else Vector((0.0, 1.0, 0.0))
    u_vec = (ref - t0 * ref.dot(t0)).normalized()
    v_vec = t0.cross(u_vec).normalized()

    cum_len = [0.0]
    for i in range(1, len(pts)):
        cum_len.append(cum_len[-1] + (pts[i] - pts[i - 1]).length)

    for idx, (p, rad) in enumerate(zip(pts, radii)):
        if idx == 0:
            tang = (pts[1] - pts[0]).normalized()
        elif idx == len(pts) - 1:
            tang = (pts[-1] - pts[-2]).normalized()
        else:
            tang = (pts[idx + 1] - pts[idx - 1]).normalized()
            if tang.length < 1e-5:
                tang = (pts[idx] - pts[idx - 1]).normalized()
        q = t0.rotation_difference(tang)
        u_vec = (q @ u_vec).normalized()
        v_vec = tang.cross(u_vec).normalized()
        t0 = tang

        ring = []
        frac = idx / max(len(pts) - 1, 1)
        flute_fade = max(0.0, 1.0 - frac * 1.15)
        for s in range(segs):
            ang = (s / segs) * math.tau
            r_eff = rad * (1.0 + flute_amp * flute_fade * math.cos(ang * flute_freq + idx * 0.18))
            offset = (u_vec * math.cos(ang) + v_vec * math.sin(ang)) * r_eff
            ring.append(sub.verts.new(p + offset))
        rings.append(ring)

    for k in range(len(rings) - 1):
        v0_uv = cum_len[k] * 0.55
        v1_uv = cum_len[k + 1] * 0.55
        for s in range(segs):
            ns = (s + 1) % segs
            f = sub.faces.new((rings[k][s], rings[k][ns], rings[k + 1][ns], rings[k + 1][s]))
            u0_uv, u1_uv = s / segs, (s + 1) / segs
            for lp, uv in zip(f.loops, ((u0_uv, v0_uv), (u1_uv, v0_uv), (u1_uv, v1_uv), (u0_uv, v1_uv))):
                lp[uv_layer].uv = uv

    if cap_start:
        vc = sub.verts.new(pts[0])
        for s in range(segs):
            ns = (s + 1) % segs
            f = sub.faces.new((rings[0][ns], rings[0][s], vc))
            a0 = (ns / segs) * math.tau
            a1 = (s / segs) * math.tau
            for lp, uv in zip(
                f.loops,
                (
                    (0.5 + 0.40 * math.cos(a0), 0.5 + 0.40 * math.sin(a0)),
                    (0.5 + 0.40 * math.cos(a1), 0.5 + 0.40 * math.sin(a1)),
                    (0.5, 0.5),
                ),
            ):
                lp[uv_layer].uv = uv
    if cap_end:
        vc = sub.verts.new(pts[-1])
        for s in range(segs):
            ns = (s + 1) % segs
            f = sub.faces.new((rings[-1][s], rings[-1][ns], vc))
            a0 = (s / segs) * math.tau
            a1 = (ns / segs) * math.tau
            for lp, uv in zip(
                f.loops,
                (
                    (0.5 + 0.40 * math.cos(a0), 0.5 + 0.40 * math.sin(a0)),
                    (0.5 + 0.40 * math.cos(a1), 0.5 + 0.40 * math.sin(a1)),
                    (0.5, 0.5),
                ),
            ):
                lp[uv_layer].uv = uv

    bmesh.ops.recalc_face_normals(sub, faces=sub.faces)
    ensure_positive_uvs(sub)
    _merge_sub(bm, sub, recalc=False)


def _add_canopy_spray_cluster(
    bm_deep: bmesh.types.BMesh,
    bm_tip: bmesh.types.BMesh,
    anchor: Vector,
    out_dir: Vector,
    rng: random.Random,
    n_cards: int = 6,
    card_len: float = 1.25,
    card_w: float = 1.02,
    arch_up: float = 0.20,
    droop_tip: float = 0.34,
    elev_lo: float = -0.18,
    elev_hi: float = 0.38,
    tip_ratio: float = 0.52,
    max_z: float = 4.65,
) -> None:
    """
    Mounts a natural multi-angle 3D whorl of curved, cambered alpha-cutout branch-spray cards
    anchored directly onto a branch node so every angle (including looking straight up from
    courtyard floor!) shows airy layered woody twigs and dozens of crisp individual leaflets.
    """
    out_h = Vector((out_dir.x, out_dir.y, 0.0))
    if out_h.length < 1e-4:
        out_h = Vector((1.0, 0.0, 0.0))
    out_h.normalize()

    for i in range(n_cards):
        az = (i / n_cards) * math.tau + rng.uniform(-0.28, 0.28)
        radial = Vector((math.cos(az), math.sin(az), 0.0))
        # Bias outward flow with rich 360-degree botanical fullness
        horiz = (radial * 0.78 + out_h * 0.32).normalized()
        elev = rng.uniform(elev_lo, elev_hi)
        # Clamp upward tilt near ceiling clearance ceiling
        if anchor.z + card_len * max(elev, 0.0) > max_z - 0.15:
            elev = min(elev, 0.06)
        b_dir = (horiz + Vector((0.0, 0.0, elev))).normalized()
        jitter = Vector((rng.uniform(-0.10, 0.10), rng.uniform(-0.10, 0.10), rng.uniform(-0.08, 0.08)))
        cl = card_len * rng.uniform(0.84, 1.16)
        cw = card_w * rng.uniform(0.84, 1.14)
        # Varied roll eliminates planar card-edge readability from every viewpoint!
        roll = rng.uniform(-42.0, 42.0)
        is_sunlit = (elev > 0.06 and rng.random() < tip_ratio + 0.18) or (rng.random() < tip_ratio * 0.55)
        tgt = bm_tip if is_sunlit else bm_deep
        add_curved_foliage_card(
            tgt,
            origin=anchor + jitter,
            direction=b_dir,
            up_hint=Vector((0.0, 0.0, 1.0)),
            length=cl,
            width=cw,
            arch_up=arch_up * rng.uniform(0.85, 1.20),
            droop_tip=droop_tip * rng.uniform(0.80, 1.25),
            camber=0.16,
            roll_deg=roll,
            segs_v=3,
            segs_u=2,
        )


# ==============================================================================
# 4. TREE A — SACRED ITHORIAN BAFFORR-LINEAGE SILVER-ASH GROVE TREE (H ~ 4.9m)
# ==============================================================================

def build_pr_tel_atrium_tree_a(cache: TelosTreeMaterialCache) -> list[bpy.types.Object]:
    """
    Majestic upscaled Ithorian *Bafforr*-lineage silver-ash grove tree (`H ~ 4.9 m`,
    `Z = [-0.22, +4.70]`, canopy radius ~`2.75 m`, walkway headroom below `Z = 1.85 m`).
    """
    rng = random.Random(395101)
    bm_bark = bmesh.new()
    bm_deep = bmesh.new()
    bm_tip = bmesh.new()

    # 1. Gracefully curving fluted primary trunk (Z = -0.22 .. +2.52m)
    trunk_pts = [
        Vector((0.00, 0.00, -0.22)),
        Vector((0.04, -0.02, 0.35)),
        Vector((0.09, -0.05, 1.05)),
        Vector((0.06, -0.03, 1.78)),
        Vector((-0.02, 0.04, 2.52)),
    ]
    trunk_rad = [0.38, 0.30, 0.25, 0.21, 0.13]
    _add_organic_branch(bm_bark, trunk_pts, trunk_rad, segs=12, flute_amp=0.14, flute_freq=6)

    # 2. Six flared organic buttress roots gripping firmly into soil bed down to Z = -0.22m
    for ri in range(6):
        ang = (ri / 6.0) * math.tau + rng.uniform(-0.18, 0.18)
        rdir = Vector((math.cos(ang), math.sin(ang), 0.0))
        reach = rng.uniform(0.78, 1.12)
        root_pts = [
            Vector((0.0, 0.0, 0.42)) + rdir * 0.16,
            rdir * (reach * 0.45) + Vector((0.0, 0.0, 0.12)),
            rdir * (reach * 0.82) + Vector((0.0, 0.0, -0.06)),
            rdir * reach + Vector((0.0, 0.0, -0.22)),
        ]
        _add_organic_branch(bm_bark, root_pts, [0.14, 0.11, 0.07, 0.035], segs=7)

    # 3. Seven sweeping primary limbs + secondary arching boughs (compact R ~ 2.75-2.95m, domed crown!)
    limb_specs = [
        (  15.0, 1.88, 1.56, 3.12, 0.12),
        (  72.0, 1.98, 1.50, 3.38, 0.10),
        ( 130.0, 1.92, 1.62, 3.16, 0.14),
        ( 192.0, 2.04, 1.54, 3.44, 0.10),
        ( 248.0, 1.90, 1.58, 3.10, 0.14),
        ( 308.0, 2.00, 1.48, 3.34, 0.12),
        (  45.0, 2.44, 0.46, 4.18, 0.02),
    ]
    spray_nodes: list[tuple[Vector, Vector, float, bool]] = []

    for idx, (az_deg, sz, reach, ez, droop_t) in enumerate(limb_specs):
        az = math.radians(az_deg + rng.uniform(-9.0, 9.0))
        d = Vector((math.cos(az), math.sin(az), 0.0))
        perp = Vector((-d.y, d.x, 0.0))
        p0 = Vector((-0.02, 0.04, sz)) if idx == 6 else Vector((0.02, 0.0, sz))
        p1 = p0 + d * (reach * 0.36) + perp * rng.uniform(-0.14, 0.14) + Vector((0.0, 0.0, (ez - sz) * 0.46))
        p2 = p0 + d * (reach * 0.74) + perp * rng.uniform(-0.18, 0.18) + Vector((0.0, 0.0, (ez - sz) * 0.88))
        p3 = p0 + d * reach + Vector((0.0, 0.0, ez - sz - droop_t))
        r_start = 0.125 if idx < 6 else 0.13
        _add_organic_branch(bm_bark, [p0, p1, p2, p3], [r_start, r_start * 0.72, r_start * 0.46, 0.030], segs=8)
        spray_nodes.append((p3, d, 0.96, idx == 6))
        spray_nodes.append((p2 + Vector((0.0, 0.0, 0.12)), d, 0.88, idx == 6))

        n_sub = 3 if idx < 6 else 4
        for si in range(n_sub):
            s_frac = 0.45 + si * 0.24 if idx < 6 else 0.38 + si * 0.18
            base_p = p1.lerp(p2, min(s_frac, 1.0)) if si == 0 else p2.lerp(p3, min(s_frac - 0.35, 1.0))
            side_ang = az + (0.68 if si % 2 == 0 else -0.68) + rng.uniform(-0.20, 0.20)
            if idx == 6:
                side_ang = (si / n_sub) * math.tau + 0.4
            sd = Vector((math.cos(side_ang), math.sin(side_ang), 0.0))
            s_reach = rng.uniform(0.50, 0.78) if idx < 6 else rng.uniform(0.66, 0.96)
            dz = rng.uniform(0.24, 0.56) if idx < 6 else rng.uniform(0.18, 0.42)
            q1 = base_p + sd * (s_reach * 0.55) + Vector((0.0, 0.0, dz * 0.65))
            q2 = base_p + sd * s_reach + Vector((0.0, 0.0, dz))
            q2.z = min(q2.z, 4.30)
            _add_organic_branch(bm_bark, [base_p, q1, q2], [0.058, 0.038, 0.018], segs=6)
            spray_nodes.append((q2, sd, 0.90, idx == 6))

    # Rounded natural domed crown sprays (gracefully peaking at Z ~ 4.65m, never flat-topped!)
    for ci in range(5):
        ca = (ci / 5.0) * math.tau + 0.25
        spray_nodes.append((
            Vector((math.cos(ca) * 0.85, math.sin(ca) * 0.85, 3.72 + (ci % 2) * 0.28)),
            Vector((math.cos(ca), math.sin(ca), 0.0)),
            0.96,
            True,
        ))
    spray_nodes.append((Vector((0.0, 0.0, 4.22)), Vector((0.0, 1.0, 0.0)), 1.02, True))

    for pos, odir, sc, is_crown in spray_nodes:
        _add_canopy_spray_cluster(
            bm_deep, bm_tip,
            anchor=pos, out_dir=odir, rng=rng,
            n_cards=6,
            card_len=1.12 * sc,
            card_w=0.94 * sc,
            arch_up=0.26 if is_crown else 0.22,
            droop_tip=0.28 if is_crown else 0.42,  # Rounded dome crown + weeping outer Bafforr drape!
            elev_lo=-0.04 if is_crown else -0.22,
            elev_hi=0.38 if is_crown else 0.28,
            tip_ratio=0.62 if is_crown else 0.48,
            max_z=4.68,
        )

    objs = []
    for name, bm, mat_k, sm, rc in [
        ("tel_tree_a_bark", bm_bark, "bark_bafforr", True, True),
        ("tel_tree_a_leaf_deep", bm_deep, "leaf_bafforr_deep", True, False),
        ("tel_tree_a_leaf_tip", bm_tip, "leaf_bafforr_tip", True, False),
    ]:
        obj = make_mesh_obj(name, bm, cache.get(mat_k), smooth=sm, recalc=rc)
        if obj is not None:
            objs.append(obj)
    return objs


# ==============================================================================
# 5. TREE B — ONDERON/DANTOOINE SCULPTURAL ORNAMENTAL CEDAR-BLBA TREE (H ~ 4.0m)
# ==============================================================================

def build_pr_tel_atrium_tree_b(cache: TelosTreeMaterialCache) -> list[bpy.types.Object]:
    """
    Sculptural upscaled warm-barked Onderon/Dantooine ornamental cedar-*blba* tree
    (`H ~ 4.0 m`, `Z = [-0.22, +3.80]`, canopy radius ~`2.05 m`, tiered emerald & warm-gold sprays).
    """
    rng = random.Random(395102)
    bm_bark = bmesh.new()
    bm_deep = bmesh.new()
    bm_gold = bmesh.new()

    # 1. Twisted twin-leader ornamental cedar-blba trunk
    main_pts = [
        Vector((0.00, 0.00, -0.22)),
        Vector((-0.06, 0.05, 0.38)),
        Vector((-0.10, 0.12, 1.08)),
        Vector((-0.02, 0.06, 1.85)),
        Vector((0.06, -0.04, 2.65)),
        Vector((0.02, -0.02, 3.18)),
    ]
    _add_organic_branch(bm_bark, main_pts, [0.30, 0.23, 0.19, 0.15, 0.10, 0.05], segs=10, flute_amp=0.11, flute_freq=5)

    twin_pts = [
        Vector((-0.05, 0.06, 0.66)),
        Vector((0.18, -0.14, 1.25)),
        Vector((0.46, -0.28, 1.92)),
        Vector((0.66, -0.34, 2.50)),
    ]
    _add_organic_branch(bm_bark, twin_pts, [0.125, 0.105, 0.072, 0.036], segs=8)

    for ri in range(5):
        ang = (ri / 5.0) * math.tau + rng.uniform(-0.20, 0.20)
        rdir = Vector((math.cos(ang), math.sin(ang), 0.0))
        reach = rng.uniform(0.62, 0.88)
        rpts = [
            Vector((0.0, 0.0, 0.32)) + rdir * 0.12,
            rdir * (reach * 0.50) + Vector((0.0, 0.0, 0.08)),
            rdir * reach + Vector((0.0, 0.0, -0.22)),
        ]
        _add_organic_branch(bm_bark, rpts, [0.11, 0.075, 0.032], segs=6)

    # 2. Tiered horizontal-sweeping ornamental boughs (3 botanical canopy cloud tiers)
    tier_branches = [
        (Vector((-0.04, 0.08, 1.48)),  25.0, 1.32, 2.04),
        (Vector((-0.04, 0.08, 1.56)), 145.0, 1.38, 2.10),
        (Vector((-0.04, 0.08, 1.52)), 260.0, 1.28, 2.00),
        (Vector((0.03, -0.01, 2.08)),  82.0, 1.26, 2.68),
        (Vector((0.03, -0.01, 2.14)), 205.0, 1.28, 2.74),
        (Vector((0.03, -0.01, 2.10)), 325.0, 1.22, 2.66),
        (Vector((0.52, -0.30, 2.25)), 310.0, 0.86, 2.72),
        (Vector((0.04, -0.03, 2.82)),  40.0, 0.84, 3.28),
        (Vector((0.04, -0.03, 2.88)), 165.0, 0.86, 3.32),
        (Vector((0.04, -0.03, 2.85)), 285.0, 0.82, 3.26),
    ]

    spray_nodes: list[tuple[Vector, Vector, float, bool]] = [
        (Vector((0.02, -0.02, 3.36)), Vector((0.0, 1.0, 0.0)), 0.94, True),
        (twin_pts[-1], Vector((0.7, -0.4, 0.0)), 0.88, True),
    ]

    for p0, az_deg, reach, ez in tier_branches:
        az = math.radians(az_deg + rng.uniform(-10.0, 10.0))
        d = Vector((math.cos(az), math.sin(az), 0.0))
        p1 = p0 + d * (reach * 0.52) + Vector((0.0, 0.0, (ez - p0.z) * 0.55))
        p2 = p0 + d * reach + Vector((0.0, 0.0, ez - p0.z))
        _add_organic_branch(bm_bark, [p0, p1, p2], [0.085, 0.055, 0.024], segs=7)
        spray_nodes.append((p2, d, 0.96, ez > 2.50))

        for sgn in (-1.0, 1.0):
            ang2 = az + sgn * 0.65 + rng.uniform(-0.15, 0.15)
            d2 = Vector((math.cos(ang2), math.sin(ang2), 0.0))
            q1 = p1.lerp(p2, 0.55)
            q2 = q1 + d2 * rng.uniform(0.44, 0.66) + Vector((0.0, 0.0, rng.uniform(0.06, 0.24)))
            q2.z = min(q2.z, 3.42)
            _add_organic_branch(bm_bark, [q1, q2], [0.042, 0.018], segs=6)
            spray_nodes.append((q2, d2, 0.86, ez > 2.50))

    for ci in range(4):
        ca = (ci / 4.0) * math.tau + 0.55
        spray_nodes.append((
            Vector((math.cos(ca) * 0.68, math.sin(ca) * 0.68, 2.88 + (ci % 2) * 0.22)),
            Vector((math.cos(ca), math.sin(ca), 0.0)),
            0.98,
            True,
        ))

    for pos, odir, sc, is_upper in spray_nodes:
        _add_canopy_spray_cluster(
            bm_deep, bm_gold,
            anchor=pos, out_dir=odir, rng=rng,
            n_cards=5,
            card_len=1.06 * sc,
            card_w=0.90 * sc,
            arch_up=0.18,
            droop_tip=0.22,  # Crisp layered horizontal-fan cedar-blba foliage pads!
            elev_lo=-0.10,
            elev_hi=0.30,
            tip_ratio=0.58 if is_upper else 0.34,
            max_z=3.80,
        )

    objs = []
    for name, bm, mat_k, sm, rc in [
        ("tel_tree_b_bark", bm_bark, "bark_cedar", True, True),
        ("tel_tree_b_leaf_deep", bm_deep, "leaf_blba_deep", True, False),
        ("tel_tree_b_leaf_gold", bm_gold, "leaf_blba_gold", True, False),
    ]:
        obj = make_mesh_obj(name, bm, cache.get(mat_k), smooth=sm, recalc=rc)
        if obj is not None:
            objs.append(obj)
    return objs


def main() -> None:
    models_dir = REPO_ROOT / "pack" / "models"
    builders = [
        ("pr_tel_atrium_tree_a.glb", build_pr_tel_atrium_tree_a, -0.22),
        ("pr_tel_atrium_tree_b.glb", build_pr_tel_atrium_tree_b, -0.22),
    ]
    with tempfile.TemporaryDirectory(prefix="pr_tel_trees_") as tmp:
        cache = TelosTreeMaterialCache(Path(tmp))
        for fname, fn, min_z in builders:
            clear_scene()
            cache.reset_for_scene()
            objs = fn(cache)
            tris = sum(sum(max(1, len(p.vertices) - 2) for p in o.data.polygons) for o in objs)
            out_path = models_dir / fname
            bmin, bmax = export_odyssey_glb(objs, out_path, target_min_z=min_z)
            sz = tuple(bmax[i] - bmin[i] for i in range(3))
            kb = out_path.stat().st_size / 1024.0
            print(
                f"  [OK] {fname:28s} | {kb:6.1f} KB | tris={tris:5d} | "
                f"size=({sz[0]:.2f},{sz[1]:.2f},{sz[2]:.2f}) "
                f"X=[{bmin[0]:+.2f},{bmax[0]:+.2f}] Y=[{bmin[1]:+.2f},{bmax[1]:+.2f}] Z=[{bmin[2]:+.2f},{bmax[2]:+.2f}]"
            )


if __name__ == "__main__":
    main()
