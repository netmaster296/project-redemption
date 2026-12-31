#!/usr/bin/env python3
"""Build Project Redemption's sculpted 'Cantina Brawler' feat icon (`pr_feat_brawler`).

Generates:
  - C:\\Users\\Jack\\project-redemption\\pack\\ui\\pr_feat_brawler.png  (256x256 RGBA master)
  - C:\\Users\\Jack\\project-redemption\\pack\\ui\\pr_feat_brawler.tga  (256x256 uncompressed 32-bit BGRA, KOTOR II spec)
  - Optional multi-scale QA contact sheet (--sheet <path>) showing 256/64/48/32px,
    KOTOR II feat-frame preview, dark/light/checkerboard alpha checks, and pure silhouette.

Pure numpy + Pillow procedural 1024x1024 analytical SDF + multi-layer 2.5D heightfield PBR
renderer -> 4x Lanczos downsampled to 256x256 with border_max_alpha == 0/255.
"""

from __future__ import annotations

import argparse
import math
import struct
from pathlib import Path

import numpy as np
from PIL import Image, ImageDraw, ImageFont

MASTER_RES = 1024
OUT_RES = 256

DEFAULT_PACK_UI = Path(r"C:\Users\Jack\project-redemption\pack\ui")


def clamp01(x: np.ndarray) -> np.ndarray:
    return np.clip(x, 0.0, 1.0)


def smoothstep(e0: float, e1: float, x: np.ndarray) -> np.ndarray:
    t = clamp01((x - e0) / (e1 - e0 + 1e-12))
    return t * t * (3.0 - 2.0 * t)


def smin(a: np.ndarray, b: np.ndarray, k: float) -> np.ndarray:
    h = np.maximum(k - np.abs(a - b), 0.0) / k
    return np.minimum(a, b) - h * h * k * 0.25


def sd_segment(
    px: np.ndarray, py: np.ndarray, ax: float, ay: float, bx: float, by: float
) -> tuple[np.ndarray, np.ndarray]:
    """Return (distance_to_segment, param_t in [0, 1])."""
    pax = px - ax
    pay = py - ay
    bax = bx - ax
    bay = by - ay
    denom = bax * bax + bay * bay + 1e-12
    t = clamp01((pax * bax + pay * bay) / denom)
    dx = pax - bax * t
    dy = pay - bay * t
    return np.sqrt(dx * dx + dy * dy + 1e-12), t


def sd_capsule(
    px: np.ndarray,
    py: np.ndarray,
    ax: float,
    ay: float,
    bx: float,
    by: float,
    ra: float,
    rb: float,
) -> tuple[np.ndarray, np.ndarray]:
    """Tapered capsule SDF returning (signed_distance, t)."""
    d, t = sd_segment(px, py, ax, ay, bx, by)
    r = ra + (rb - ra) * t
    return d - r, t


def sd_rounded_box(
    px: np.ndarray,
    py: np.ndarray,
    cx: float,
    cy: float,
    hx: float,
    hy: float,
    r: float,
    angle: float = 0.0,
) -> np.ndarray:
    dx = px - cx
    dy = py - cy
    if angle != 0.0:
        c = math.cos(angle)
        s = math.sin(angle)
        rx = dx * c + dy * s
        ry = -dx * s + dy * c
    else:
        rx, ry = dx, dy
    qx = np.abs(rx) - (hx - r)
    qy = np.abs(ry) - (hy - r)
    out = np.sqrt(np.maximum(qx, 0.0) ** 2 + np.maximum(qy, 0.0) ** 2 + 1e-12)
    inside = np.minimum(np.maximum(qx, qy), 0.0)
    return out + inside - r


def sd_polygon(px: np.ndarray, py: np.ndarray, pts: list[tuple[float, float]]) -> np.ndarray:
    """Exact 2D polygon signed distance (negative inside)."""
    n = len(pts)
    d2 = np.full_like(px, 1e9)
    sign = np.ones_like(px)
    for i in range(n):
        ax, ay = pts[i]
        bx, by = pts[(i + 1) % n]
        ex, ey = bx - ax, by - ay
        wx, wy = px - ax, py - ay
        t = clamp01((wx * ex + wy * ey) / (ex * ex + ey * ey + 1e-12))
        dx = wx - ex * t
        dy = wy - ey * t
        d2 = np.minimum(d2, dx * dx + dy * dy)
        c1 = py >= ay
        c2 = py < by
        c3 = ex * wy > ey * wx
        cond = (c1 & c2 & c3) | (~c1 & ~c2 & ~c3)
        sign = np.where(cond, -sign, sign)
    return sign * np.sqrt(d2 + 1e-12)


def fbm_noise(u: np.ndarray, v: np.ndarray, seed: int = 7) -> np.ndarray:
    """Deterministic smooth multi-octave procedural noise in [-1, 1]."""
    rng = np.random.default_rng(seed)
    acc = np.zeros_like(u)
    amp = 0.55
    freq = 6.5
    for _ in range(5):
        ang1 = float(rng.uniform(0.0, math.tau))
        ang2 = float(rng.uniform(0.0, math.tau))
        ph1 = float(rng.uniform(0.0, math.tau))
        ph2 = float(rng.uniform(0.0, math.tau))
        k1x, k1y = math.cos(ang1) * freq, math.sin(ang1) * freq
        k2x, k2y = math.cos(ang2) * freq * 1.41, math.sin(ang2) * freq * 1.41
        acc += amp * (np.sin(u * k1x + v * k1y + ph1) * np.cos(u * k2x + v * k2y + ph2))
        amp *= 0.52
        freq *= 1.94
    return np.clip(acc, -1.0, 1.0)


def pitched_relief(sd: np.ndarray, bevel_w: float, crown: float, roof_pow: float = 0.65) -> np.ndarray:
    """Chiseled pitched-roof relief height from signed distance (negative inside)."""
    depth = np.maximum(-sd, 0.0)
    ramp = clamp01(depth / (bevel_w + 1e-12))
    return crown * (ramp ** roof_pow)


def render_brawler_fist(res: int = MASTER_RES) -> Image.Image:
    """Sculpt a heavy, weathered, tape-wrapped & iron-bronze plated clenched brawler's fist."""
    lin = np.linspace(-1.0, 1.0, res, dtype=np.float32)
    gx, gy = np.meshgrid(lin, lin)

    # Scale space (~1.22x fuller fist in frame) & tilt -10 deg for dynamic punch posture
    scale = 0.815
    sx = gx * scale
    sy = (gy - 0.010) * scale
    tilt = math.radians(-10.0)
    ct, st = math.cos(tilt), math.sin(tilt)
    u = sx * ct - sy * st
    v = sx * st + sy * ct

    # Procedural fine micro-details
    n_coarse = fbm_noise(u * 2.1, v * 2.1, seed=101)
    n_fine = fbm_noise(u * 7.2, v * 7.2, seed=207)
    n_grime = fbm_noise(u * 3.4 + 0.9, v * 3.4 - 0.6, seed=313)
    brushed = fbm_noise(u * 22.0 + v * 4.0, v * 2.8, seed=419)
    hammered = fbm_noise(u * 9.5, v * 9.5, seed=523)

    # Woven dirty linen cloth wrap grain
    weave_a = np.sin((u * 0.95 + v * 0.42) * 165.0) * 0.5 + 0.5
    weave_b = np.sin((u * 0.42 - v * 0.95) * 165.0) * 0.5 + 0.5
    cloth_weave = (weave_a * 0.5 + weave_b * 0.5) - 0.5

    # Sharp battle scars / metal gouges across knuckles & thumb guard
    scratches = np.zeros_like(u)
    scratch_defs = [
        (-0.42, -0.44, -0.21, -0.23, 0.0085, 1.00),
        (-0.34, -0.47, -0.26, -0.33, 0.0065, 0.78),
        (-0.07, -0.52, 0.14, -0.28, 0.0095, 1.00),
        (0.06, -0.49, 0.01, -0.31, 0.0065, 0.80),
        (0.24, -0.41, 0.41, -0.22, 0.0085, 0.92),
        (-0.18, 0.03, 0.06, 0.12, 0.0080, 0.85),
        (-0.28, 0.48, -0.08, 0.56, 0.0070, 0.70),
    ]
    for ax, ay, bx, by, w_s, amp_s in scratch_defs:
        ds, _ = sd_segment(u, v, ax, ay, bx, by)
        scratches = np.maximum(scratches, amp_s * (1.0 - smoothstep(0.0, w_s, ds)))

    # =========================================================================
    # LAYER 1 (BACK): Heavy Wrapped Forearm / Wrist Cuff + Iron Clasp
    # =========================================================================
    wrist_poly = [
        (-0.37, 0.22),
        (0.35, 0.22),
        (0.28, 0.68),
        (-0.02, 0.78),
        (-0.32, 0.67),
    ]
    sd_wrist = sd_polygon(u, v, wrist_poly) - 0.034
    wrist_cyl = np.sqrt(np.maximum(1.0 - ((u + 0.02) / 0.40) ** 2, 0.0))
    h_wrist = pitched_relief(sd_wrist, 0.085, 0.22, 0.62) + 0.15 * wrist_cyl * smoothstep(0.02, -0.04, sd_wrist)

    # Heavy overlapping crisscross cloth hand-wraps around the lower forearm
    w_phase1 = (v * 0.94 + u * 0.34) * 30.0 + 0.3
    w_phase2 = (v * 0.94 - u * 0.34) * 30.0 + 2.1
    band1 = np.sin(w_phase1)
    band2 = np.sin(w_phase2)
    wrap_h = np.maximum(band1, band2 * 0.88)
    wrap_edge_groove = np.minimum(np.abs(band1), np.abs(band2))
    wrap_crease = 1.0 - smoothstep(0.0, 0.22, wrap_edge_groove)
    h_wrist += (0.048 * smoothstep(-0.35, 0.50, wrap_h) - 0.032 * wrap_crease + 0.010 * cloth_weave) * smoothstep(
        0.01, -0.03, sd_wrist
    )

    # Thick bolted dark oiled-leather wrist cuff belt across mid-wrist
    sd_cuff = sd_rounded_box(u, v, -0.02, 0.47, 0.335, 0.078, 0.028, angle=math.radians(2.5))
    sd_cuff = np.maximum(sd_cuff, sd_wrist - 0.018)
    h_cuff = (
        0.26
        + pitched_relief(sd_cuff, 0.048, 0.18, 0.56)
        + 0.065 * wrist_cyl * smoothstep(0.01, -0.02, sd_cuff)
        + 0.010 * n_fine
    )
    # Recessed stitching tracks along top and bottom of leather cuff
    cuff_y = (v - 0.47) - (u + 0.02) * math.tan(math.radians(2.5))
    stitch_track = (np.abs(np.abs(cuff_y) - 0.052) < 0.009) & (np.sin(u * 95.0) > 0.1) & (sd_cuff < -0.01)
    h_cuff -= np.where(stitch_track, 0.018, 0.0)

    # Forged iron-bronze buckle frame + 2 heavy dome rivets on wrist cuff
    sd_buckle = sd_rounded_box(u, v, 0.125, 0.475, 0.082, 0.066, 0.016, angle=math.radians(2.5))
    sd_buckle_in = sd_rounded_box(u, v, 0.125, 0.475, 0.034, 0.026, 0.006, angle=math.radians(2.5))
    sd_buckle_bar = sd_rounded_box(u, v, 0.125, 0.475, 0.012, 0.042, 0.004, angle=math.radians(2.5))
    sd_buckle_frame = np.minimum(np.maximum(sd_buckle, -sd_buckle_in), sd_buckle_bar)
    h_buckle = 0.38 + pitched_relief(sd_buckle_frame, 0.028, 0.16, 0.52)

    sd_riv1 = np.sqrt((u + 0.185) ** 2 + (v - 0.468) ** 2 + 1e-12) - 0.028
    sd_riv2 = np.sqrt((u + 0.055) ** 2 + (v - 0.472) ** 2 + 1e-12) - 0.028
    sd_rivs = np.minimum(sd_riv1, sd_riv2)
    h_rivs = 0.40 + pitched_relief(sd_rivs, 0.026, 0.12, 0.52)

    sd_wrist_metal = np.minimum(sd_buckle_frame, sd_rivs)
    h_wrist_metal = np.where(sd_buckle_frame < sd_rivs, h_buckle, h_rivs)

    # =========================================================================
    # LAYER 2 (MID): Muscular Palm Base & Outer Brawler Heel (Dark Oiled Leather)
    # =========================================================================
    palm_poly = [
        (-0.50, -0.08),
        (0.49, -0.04),
        (0.51, 0.14),
        (0.34, 0.35),
        (-0.34, 0.37),
        (-0.53, 0.19),
    ]
    sd_palm = sd_polygon(u, v, palm_poly) - 0.052
    palm_dome = np.sqrt(np.maximum(1.0 - (u / 0.60) ** 2 - ((v - 0.14) / 0.32) ** 2, 0.0))
    h_palm = (
        0.18
        + pitched_relief(sd_palm, 0.12, 0.28, 0.66)
        + 0.16 * palm_dome * smoothstep(0.02, -0.04, sd_palm)
        + 0.012 * n_fine
    )
    # Diagonal battered cloth wrap strap crossing continuously from under thumb across right palm
    sd_palm_strap = sd_rounded_box(u, v, 0.14, 0.21, 0.34, 0.062, 0.022, angle=math.radians(-24.0))
    sd_palm_strap = np.maximum(sd_palm_strap, sd_palm - 0.005)
    h_palm_strap = 0.36 + pitched_relief(sd_palm_strap, 0.045, 0.14, 0.58) + 0.012 * cloth_weave

    # =========================================================================
    # LAYER 3 (HERO): Compact Muscular Clenched Fingers + Forged Iron-Bronze Knuckles
    # =========================================================================
    # Compact, powerful boxer's fist proportions (wider, tighter, lower profile than tall thin pills!)
    # (cx, top_y, bot_y, half_w, angle_deg, height_boost)
    finger_specs = [
        (-0.420, -0.425, 0.055, 0.136, -6.5, 0.015),  # Index (broad, heavy)
        (-0.142, -0.505, 0.075, 0.144, -2.0, 0.055),  # Middle (highest impact crown!)
        (0.142, -0.460, 0.095, 0.138, 3.0, 0.028),    # Ring
        (0.405, -0.345, 0.145, 0.126, 9.0, -0.015),   # Pinky (tucked tight on outer right)
    ]

    sd_fingers_all = np.full_like(u, 1e9)
    h_fingers_all = np.zeros_like(u)
    knuckle_plate_sd_all = np.full_like(u, 1e9)
    h_plates_all = np.zeros_like(u)
    cleft_ao = np.ones_like(u)

    for idx, (cx, top_y, bot_y, hw, ang_deg, boost) in enumerate(finger_specs):
        ang = math.radians(ang_deg)
        cy = 0.5 * (top_y + bot_y)
        hy = 0.5 * (bot_y - top_y)
        sd_f = sd_rounded_box(u, v, cx, cy, hw, hy, hw * 0.64, angle=ang)

        c_a, s_a = math.cos(ang), math.sin(ang)
        lu = (u - cx) * c_a + (v - cy) * s_a
        lv = -(u - cx) * s_a + (v - cy) * c_a

        cyl_x = np.sqrt(np.maximum(1.0 - (lu / (hw * 1.03)) ** 2, 0.0))
        arch_y = np.sqrt(np.maximum(1.0 - ((lv + 0.01) / (hy * 1.05)) ** 2, 0.0))

        # Horizontal curled-finger crease line separating upper phalanx from tucked lower curl
        curl_fold = np.exp(-((lv - hy * 0.20) / 0.030) ** 2) * 0.065
        # Ribbed cloth tape wraps over the lower curled knuckles
        tape_band = np.sin((lv * 40.0 + lu * 12.0) + idx * 1.4)
        tape_ridge = 0.026 * smoothstep(-0.2, 0.5, tape_band) * smoothstep(-0.06, 0.06, lv)

        h_f = (
            0.34
            + boost
            + pitched_relief(sd_f, 0.072, 0.26, 0.60)
            + 0.24 * cyl_x * (0.45 + 0.55 * arch_y)
            - curl_fold
            + tape_ridge
            + 0.010 * cloth_weave
        )

        # Aggressive chiseled octagonal forged iron-bronze knuckle armor cap crowning top of each finger!
        plate_cy = top_y + 0.145
        pw = hw * 0.94
        ph_top = 0.118
        ph_bot = 0.132
        ku = (u - cx) * c_a + (v - plate_cy) * s_a
        kv = -(u - cx) * s_a + (v - plate_cy) * c_a
        plate_pts = [
            (-pw * 0.62, -ph_top),
            (pw * 0.62, -ph_top),
            (pw, -ph_top * 0.28),
            (pw * 0.96, ph_bot * 0.58),
            (pw * 0.55, ph_bot),
            (-pw * 0.55, ph_bot),
            (-pw * 0.96, ph_bot * 0.58),
            (-pw, -ph_top * 0.28),
        ]
        sd_p = sd_polygon(ku, kv, plate_pts) - 0.010
        # Bold pitched-roof metallic pyramid facet + sharp center ridge crest!
        roof = pitched_relief(sd_p, 0.088, 0.28, 0.54)
        center_crest = np.maximum(0.0, 1.0 - np.abs(ku) / (pw * 0.88)) * 0.085 * smoothstep(0.01, -0.02, sd_p)
        impact_brow = np.exp(-((kv + 0.010) / 0.044) ** 2) * 0.070 * smoothstep(0.01, -0.02, sd_p)
        # Heavy forged iron spike-rivet on each knuckle cap
        sd_stud = np.sqrt(ku * ku + (kv + 0.036) ** 2 + 1e-12) - 0.028
        stud_h = pitched_relief(sd_stud, 0.025, 0.095, 0.48)
        h_p = (
            0.58
            + boost
            + roof
            + center_crest
            + impact_brow
            + stud_h
            - 0.045 * scratches
            + 0.012 * hammered
            + 0.010 * brushed
        )

        # Deep crisp AO cleft where adjacent fingers meet
        near_other = smoothstep(0.062, -0.008, sd_fingers_all) * smoothstep(0.062, -0.008, sd_f)
        cleft_ao *= 1.0 - 0.78 * near_other

        win_f = (sd_f < 0.0) & ((sd_fingers_all >= 0.0) | (h_f > h_fingers_all))
        h_fingers_all = np.where(win_f, h_f, h_fingers_all)
        sd_fingers_all = np.minimum(sd_fingers_all, sd_f)

        win_p = (sd_p < 0.0) & ((knuckle_plate_sd_all >= 0.0) | (h_p > h_plates_all))
        h_plates_all = np.where(win_p, h_p, h_plates_all)
        knuckle_plate_sd_all = np.minimum(knuckle_plate_sd_all, sd_p)

    # Heavy dark gunmetal knuckle-duster bridge bar spanning behind the 4 knuckle plates
    _, kbar_t = sd_capsule(u, v, -0.47, -0.29, 0.46, -0.22, 0.065, 0.055)
    kbar_arch = np.sin(kbar_t * math.pi) * 0.058
    sd_kbar, _ = sd_capsule(u, v + kbar_arch * 0.60, -0.46, -0.28, 0.45, -0.21, 0.056, 0.048)
    h_kbar = 0.56 + pitched_relief(sd_kbar, 0.045, 0.16, 0.56) - 0.030 * scratches + 0.010 * hammered

    # Razor-sharp inter-finger dark crevices carved deeply so 4 fingers count unmistakably at 32px!
    trench_defs = [
        (-0.282, -0.52, 0.12),
        (0.000, -0.54, 0.14),
        (0.278, -0.48, 0.18),
    ]
    for tx, ty0, ty1 in trench_defs:
        dt = np.abs(u - tx)
        in_y = smoothstep(ty0, ty0 + 0.08, v) * smoothstep(ty1, ty1 - 0.09, v)
        trench = (1.0 - smoothstep(0.005, 0.038, dt)) * in_y
        h_fingers_all -= 0.22 * trench
        h_plates_all -= 0.16 * trench
        cleft_ao *= 1.0 - 0.72 * trench

    # =========================================================================
    # LAYER 4 (FOREGROUND): Heavy Locked Boxer's Thumb Across Index & Middle
    # =========================================================================
    # Bold muscular thumb wrapping powerfully from left palm heel across the lower curled fingers
    sd_thumb_base, _ = sd_capsule(u, v, -0.42, 0.30, -0.39, 0.095, 0.155, 0.148)
    sd_thumb_tip, tt_t = sd_capsule(u, v, -0.37, 0.092, 0.155, 0.035, 0.142, 0.114)
    sd_thumb = smin(sd_thumb_base, sd_thumb_tip, 0.052)

    h_thumb = (
        0.62
        + pitched_relief(sd_thumb, 0.105, 0.38, 0.58)
        + 0.055 * np.exp(-((tt_t - 0.45) / 0.30) ** 2) * smoothstep(0.01, -0.04, sd_thumb_tip)
    )
    thumb_tape = np.sin((u * 0.96 + v * 0.44) * 36.0 + 0.4)
    thumb_tape_crease = 1.0 - smoothstep(0.0, 0.22, np.abs(thumb_tape))
    h_thumb += (0.032 * smoothstep(-0.25, 0.45, thumb_tape) - 0.022 * thumb_tape_crease + 0.010 * cloth_weave) * smoothstep(
        0.01, -0.03, sd_thumb
    )

    # Heavy chiseled iron-bronze thumb guard plate locked over the distal thumb!
    thumb_ang = math.radians(-6.5)
    tu = (u - 0.035) * math.cos(thumb_ang) + (v - 0.046) * math.sin(thumb_ang)
    tv = -(u - 0.035) * math.sin(thumb_ang) + (v - 0.046) * math.cos(thumb_ang)
    thumb_plate_pts = [
        (-0.160, -0.096),
        (0.125, -0.086),
        (0.180, -0.015),
        (0.168, 0.058),
        (0.095, 0.092),
        (-0.152, 0.096),
        (-0.190, 0.012),
    ]
    sd_thumb_plate = sd_polygon(tu, tv, thumb_plate_pts) - 0.012
    sd_thumb_plate = np.maximum(sd_thumb_plate, sd_thumb - 0.005)
    h_thumb_plate = (
        0.78
        + pitched_relief(sd_thumb_plate, 0.078, 0.28, 0.52)
        + 0.062 * np.maximum(0.0, 1.0 - np.abs(tv) / 0.085) * smoothstep(0.01, -0.02, sd_thumb_plate)
        - 0.040 * scratches
        + 0.012 * hammered
        + 0.010 * brushed
    )
    # Heavy forged thumb joint stud
    sd_thumb_stud = np.sqrt((u + 0.285) ** 2 + (v - 0.115) ** 2 + 1e-12) - 0.052
    h_thumb_stud = 0.78 + pitched_relief(sd_thumb_stud, 0.046, 0.22, 0.48) - 0.022 * scratches

    # =========================================================================
    # COMPOSITE Z-BUFFER, MATERIAL IDs & DEEP CONTACT AO
    # =========================================================================
    # Material IDs:
    #   1 = dark bruised oiled leather (wrist cuff, palm heel)
    #   2 = gritty stained cantina linen wraps (fingers, wrist wrap, thumb wrap, palm strap)
    #   3 = forged bruised iron-bronze armor plates (4 knuckles, thumb guard, wrist buckle, studs)
    #   4 = hammered blackened gunmetal bar (knuckle spine)

    sd_body_union = smin(sd_wrist, sd_palm, 0.042)
    sd_total = np.minimum(
        sd_body_union,
        np.minimum(sd_fingers_all, np.minimum(sd_thumb, np.minimum(knuckle_plate_sd_all, sd_kbar))),
    )

    height = np.zeros_like(u)
    mat = np.zeros_like(u, dtype=np.int32)
    ao = np.ones_like(u)

    def paint_layer(
        sd_layer: np.ndarray,
        h_layer: np.ndarray,
        mat_id: int,
        shadow_radius: float = 0.0,
        shadow_strength: float = 0.0,
        force_front: bool = False,
    ) -> None:
        nonlocal height, mat, ao
        if shadow_radius > 0.0 and shadow_strength > 0.0:
            sh = 1.0 - smoothstep(-0.005, shadow_radius, sd_layer)
            ao *= 1.0 - shadow_strength * sh * (sd_layer >= 0.0)
        inside = sd_layer < 0.0
        if force_front:
            height = np.where(inside, h_layer, height)
        else:
            height = np.where(inside, np.maximum(height, h_layer), height)
        mat = np.where(inside, mat_id, mat)

    # 1. Wrist wraps -> leather cuff -> metal clasp & rivets
    paint_layer(sd_wrist, h_wrist, 2)
    ao *= np.where(sd_wrist < 0.0, 1.0 - 0.45 * wrap_crease, 1.0)
    paint_layer(sd_cuff, h_cuff, 1, shadow_radius=0.055, shadow_strength=0.62)
    paint_layer(sd_wrist_metal, h_wrist_metal, 3, shadow_radius=0.036, shadow_strength=0.60, force_front=True)

    # 2. Palm base (dark oiled leather) + diagonal palm cloth wrap
    paint_layer(sd_palm, h_palm, 1, shadow_radius=0.072, shadow_strength=0.64)
    paint_layer(sd_palm_strap, h_palm_strap, 2, shadow_radius=0.045, shadow_strength=0.52)

    # 3. Four tightly curled wrapped fingers + deep inter-finger cleft AO
    paint_layer(sd_fingers_all, h_fingers_all, 2, shadow_radius=0.068, shadow_strength=0.68)
    ao *= np.where(sd_fingers_all < 0.05, cleft_ao, 1.0)

    # 4. Blackened gunmetal knuckle spine bar
    paint_layer(sd_kbar, h_kbar, 4, shadow_radius=0.048, shadow_strength=0.62)

    # 5. Four sculpted forged iron-bronze knuckle plates!
    paint_layer(knuckle_plate_sd_all, h_plates_all, 3, shadow_radius=0.058, shadow_strength=0.72, force_front=True)

    # 6. Heavy foreground clenched thumb (casts deep dramatic shadow onto curled fingers behind!)
    sd_thumb_sh = smin(
        sd_capsule(u - 0.022, v - 0.030, -0.42, 0.30, -0.39, 0.095, 0.155, 0.148)[0],
        sd_capsule(u - 0.022, v - 0.030, -0.37, 0.092, 0.155, 0.035, 0.142, 0.114)[0],
        0.052,
    )
    thumb_cast = (1.0 - smoothstep(-0.012, 0.105, sd_thumb_sh)) * (sd_thumb >= 0.0)
    ao *= 1.0 - 0.80 * thumb_cast
    paint_layer(sd_thumb, h_thumb, 2, shadow_radius=0.042, shadow_strength=0.55, force_front=True)
    ao *= np.where(sd_thumb < 0.0, 1.0 - 0.38 * thumb_tape_crease, 1.0)

    # Thumb iron-bronze knuckle stud + distal thumb guard plate
    paint_layer(sd_thumb_stud, h_thumb_stud, 3, shadow_radius=0.042, shadow_strength=0.65, force_front=True)
    paint_layer(sd_thumb_plate, h_thumb_plate, 3, shadow_radius=0.052, shadow_strength=0.68, force_front=True)

    # Darken battle gouges on metallic plates for crisp weathered depth
    ao *= 1.0 - 0.55 * scratches * ((mat == 3) | (mat == 4))

    # =========================================================================
    # SURFACE NORMALS & CURVATURE FROM SCULPTED HEIGHTFIELD
    # =========================================================================
    grad_y, grad_x = np.gradient(height)
    normal_gain = 52.0
    nx = -grad_x * normal_gain
    ny = -grad_y * normal_gain
    nz = np.ones_like(height)
    inv_len = 1.0 / np.sqrt(nx * nx + ny * ny + nz * nz + 1e-12)
    nx *= inv_len
    ny *= inv_len
    nz *= inv_len

    lap = (
        np.roll(height, 1, axis=0)
        + np.roll(height, -1, axis=0)
        + np.roll(height, 1, axis=1)
        + np.roll(height, -1, axis=1)
        - 4.0 * height
    )
    convex = clamp01(-lap * 90.0)
    cavity = clamp01(lap * 105.0)
    ao = clamp01(ao * (1.0 - 0.55 * cavity))

    # =========================================================================
    # RICH, GRITTY, HIGH-CONTRAST LINEAR PBR MATERIALS (No washed-out white!)
    # =========================================================================
    albedo_r = np.zeros_like(u)
    albedo_g = np.zeros_like(u)
    albedo_b = np.zeros_like(u)
    metallic = np.zeros_like(u)
    roughness = np.full_like(u, 0.72)

    # Material 1: Deep bruised espresso-walnut oiled leather (palm heel, bolted wrist cuff)
    m1 = mat == 1
    grime1 = 0.78 + 0.22 * n_coarse + 0.14 * n_fine
    albedo_r = np.where(m1, 0.145 * grime1, albedo_r)
    albedo_g = np.where(m1, 0.068 * grime1, albedo_g)
    albedo_b = np.where(m1, 0.034 * grime1, albedo_b)
    metallic = np.where(m1, 0.04, metallic)
    roughness = np.where(m1, 0.44, roughness)

    # Material 2: Gritty weathered cantina hand-wraps (smoked rawhide / stained dusty linen)
    m2 = mat == 2
    stain = clamp01(0.5 + 0.5 * n_grime)
    vertical_grime = smoothstep(-0.30, 0.65, v) * 0.28
    cloth_v = 0.90 + 0.16 * n_coarse + 0.12 * cloth_weave - 0.28 * stain - vertical_grime
    albedo_r = np.where(m2, 0.44 * cloth_v, albedo_r)
    albedo_g = np.where(m2, 0.30 * cloth_v, albedo_g)
    albedo_b = np.where(m2, 0.175 * cloth_v, albedo_b)
    metallic = np.where(m2, 0.0, metallic)
    roughness = np.where(m2, 0.86, roughness)

    # Material 3: Forged weathered iron-bronze knuckle & thumb plates (bruised bronze-copper + steel edge wear!)
    m3 = mat == 3
    patina = clamp01(0.5 + 0.5 * n_grime)
    metal_var = 0.86 + 0.16 * brushed + 0.14 * hammered
    edge_wear = clamp01(convex * 0.85 + scratches * 1.0)
    r3 = (0.58 * (1.0 - patina * 0.28) + 0.34 * edge_wear) * metal_var
    g3 = (0.34 * (1.0 - patina * 0.32) + 0.30 * edge_wear) * metal_var
    b3 = (0.14 * (1.0 - patina * 0.28) + 0.22 * edge_wear) * metal_var
    albedo_r = np.where(m3, r3, albedo_r)
    albedo_g = np.where(m3, g3, albedo_g)
    albedo_b = np.where(m3, b3, albedo_b)
    metallic = np.where(m3, 0.92, metallic)
    roughness = np.where(m3, 0.24 - 0.09 * edge_wear, roughness)

    # Material 4: Hammered blackened gunmetal iron knuckle bar
    m4 = mat == 4
    bar_var = 0.84 + 0.16 * brushed + 0.12 * hammered
    albedo_r = np.where(m4, 0.18 * bar_var, albedo_r)
    albedo_g = np.where(m4, 0.16 * bar_var, albedo_g)
    albedo_b = np.where(m4, 0.15 * bar_var, albedo_b)
    metallic = np.where(m4, 0.86, metallic)
    roughness = np.where(m4, 0.32, roughness)

    # =========================================================================
    # DRAMATIC KOTOR-STYLE STUDIO PBR LIGHTING (Physical F0, Linear -> ACES -> sRGB)
    # =========================================================================
    def norm3(x: float, y: float, z: float) -> tuple[float, float, float]:
        l = math.sqrt(x * x + y * y + z * z)
        return x / l, y / l, z / l

    # Key: bold warm forged amber-gold from upper-left
    lx1, ly1, lz1 = norm3(-0.62, -0.64, 0.45)
    # Subtle warm top-front fill
    lx2, ly2, lz2 = norm3(0.10, -0.25, 0.96)
    # Rim: crisp cool KOTOR cyan-steel bounce from lower-right
    lx3, ly3, lz3 = norm3(0.76, 0.50, 0.41)

    ndv = np.maximum(nz, 0.04)

    def light_contrib(
        lx: float,
        ly: float,
        lz: float,
        col: tuple[float, float, float],
        spec_boost: float = 1.0,
    ) -> tuple[np.ndarray, np.ndarray, np.ndarray]:
        ndl = np.maximum(nx * lx + ny * ly + nz * lz, 0.0)
        hx, hy, hz = lx, ly, lz + 1.0
        hl = math.sqrt(hx * hx + hy * hy + hz * hz)
        hx, hy, hz = hx / hl, hy / hl, hz / hl
        ndh = np.maximum(nx * hx + ny * hy + nz * hz, 0.0)
        # Physical dielectric F0 = 0.04 (keeps leather dark & cloth rich!), metallic F0 = albedo
        f0_r = 0.04 * (1.0 - metallic) + albedo_r * metallic
        f0_g = 0.04 * (1.0 - metallic) + albedo_g * metallic
        f0_b = 0.04 * (1.0 - metallic) + albedo_b * metallic
        shininess = np.clip(2.0 / (roughness * roughness + 0.025) - 2.0, 4.0, 180.0)
        # Energy-normalized Blinn-Phong specular lobe (suppressed on matte cloth, blazing on metal!)
        spec_scale = (0.14 + 2.15 * metallic) * (1.0 - 0.72 * roughness) * spec_boost
        spec_lobe = (ndh ** shininess) * spec_scale * ndl
        fresnel = ((1.0 - ndv) ** 4.0) * (0.18 + 0.82 * metallic) * ndl
        diff_w = (1.0 - 0.80 * metallic) * ndl
        sr = f0_r * (spec_lobe + 0.35 * fresnel)
        sg = f0_g * (spec_lobe + 0.35 * fresnel)
        sb = f0_b * (spec_lobe + 0.35 * fresnel)
        return (
            (albedo_r * diff_w + sr) * col[0],
            (albedo_g * diff_w + sg) * col[1],
            (albedo_b * diff_w + sb) * col[2],
        )

    r1, g1, b1 = light_contrib(lx1, ly1, lz1, (1.85, 1.48, 1.02), spec_boost=1.55)
    r2, g2, b2 = light_contrib(lx2, ly2, lz2, (0.34, 0.29, 0.24), spec_boost=0.45)
    r3, g3, b3 = light_contrib(lx3, ly3, lz3, (0.42, 0.86, 1.04), spec_boost=1.45)

    # Low ambient floor so crevices stay genuinely dark, moody & gritty!
    amb = 0.085 * ao
    ao_light = 0.10 + 0.90 * ao
    col_r = albedo_r * amb + (r1 + r2 + r3) * ao_light
    col_g = albedo_g * amb + (g1 + g2 + g3) * ao_light
    col_b = albedo_b * amb + (b1 + b2 + b3) * ao_light

    # Chiseled forged-bronze & steel-edge micro-glint on metal plates and battle scratches
    metal_mask = ((mat == 3) | (mat == 4)) & (sd_total < 0.0)
    glint = np.where(metal_mask, convex * 0.62 + scratches * 0.48, 0.0) * (0.20 + 0.80 * ao)
    col_r += glint * 1.15
    col_g += glint * 0.78
    col_b += glint * 0.38

    # Subtle cyan-steel rim catch-light along right/bottom grazing edges (anchors icon in KOTOR II teal UI!)
    rim_graze = ((1.0 - ndv) ** 2.6) * clamp01(nx * 0.72 + ny * 0.50) * (0.25 + 0.75 * ao)
    col_r += rim_graze * 0.14
    col_g += rim_graze * 0.34
    col_b += rim_graze * 0.40

    # =========================================================================
    # CRISP OBSIDIAN-IRON BEVEL OUTLINE (Zero fuzzy sticker glow!)
    # =========================================================================
    aa = 2.0 / res
    body_mask = 1.0 - smoothstep(-aa, aa, sd_total)

    # Tight crisp dark iron-obsidian outline (~2.6px at 256px) for razor readability on light & dark UI
    outline_w = 0.022
    outline_mask = (1.0 - smoothstep(outline_w - aa, outline_w + aa, sd_total)) * (1.0 - body_mask)

    # Ultra-subtle tight bronze-steel drop shadow/rim (fades within 0.028, strictly zero near borders)
    border_dist = np.minimum(1.0 - np.abs(gx), 1.0 - np.abs(gy))
    safe_margin = smoothstep(0.045, 0.115, border_dist)
    rim_sd = np.maximum(sd_total - outline_w, 0.0)
    subtle_aura = np.exp(-rim_sd / 0.022) * 0.24 * (1.0 - body_mask) * safe_margin

    # Darken outer 2% bevel inside silhouette for sculpted coin/medallion weight
    inner_edge = 1.0 - smoothstep(-0.028, 0.0, sd_total)
    edge_shade = 0.52 + 0.48 * inner_edge
    col_r *= edge_shade
    col_g *= edge_shade
    col_b *= edge_shade

    # Proper ACES Filmic tonemap + sRGB encoding (preserves deep bruised shadows & luminous bronze highlights!)
    def aces_srgb(c: np.ndarray) -> np.ndarray:
        x = np.maximum(c * 1.15, 0.0)
        tm = (x * (2.51 * x + 0.03)) / (x * (2.43 * x + 0.59) + 0.14)
        tm = clamp01(tm)
        return np.where(tm <= 0.0031308, tm * 12.92, 1.055 * (tm ** (1.0 / 2.4)) - 0.055)

    col_r = clamp01(aces_srgb(col_r))
    col_g = clamp01(aces_srgb(col_g))
    col_b = clamp01(aces_srgb(col_b))

    # Premultiplied composite: subtle rim -> crisp dark iron outline -> sculpted fist
    out_r = 0.72 * subtle_aura
    out_g = 0.42 * subtle_aura
    out_b = 0.18 * subtle_aura
    out_a = subtle_aura

    ol_r, ol_g, ol_b = 0.055, 0.042, 0.035
    out_r = out_r * (1.0 - outline_mask) + ol_r * outline_mask
    out_g = out_g * (1.0 - outline_mask) + ol_g * outline_mask
    out_b = out_b * (1.0 - outline_mask) + ol_b * outline_mask
    out_a = out_a * (1.0 - outline_mask) + outline_mask

    out_r = out_r * (1.0 - body_mask) + col_r * body_mask
    out_g = out_g * (1.0 - body_mask) + col_g * body_mask
    out_b = out_b * (1.0 - body_mask) + col_b * body_mask
    out_a = out_a * (1.0 - body_mask) + body_mask

    safe_a = np.maximum(out_a, 1e-6)
    rgb_r = np.where(out_a > 1e-4, clamp01(out_r / safe_a), 0.0)
    rgb_g = np.where(out_a > 1e-4, clamp01(out_g / safe_a), 0.0)
    rgb_b = np.where(out_a > 1e-4, clamp01(out_b / safe_a), 0.0)

    out_a = np.where(border_dist < 0.035, 0.0, clamp01(out_a))

    rgba = np.stack(
        [
            (rgb_r * 255.0 + 0.5).astype(np.uint8),
            (rgb_g * 255.0 + 0.5).astype(np.uint8),
            (rgb_b * 255.0 + 0.5).astype(np.uint8),
            (out_a * 255.0 + 0.5).astype(np.uint8),
        ],
        axis=-1,
    )
    img_hi = Image.fromarray(rgba, mode="RGBA")
    img_out = img_hi.resize((OUT_RES, OUT_RES), Image.Resampling.LANCZOS)

    # Guarantee 0/255 alpha on outer 2px border after Lanczos filter
    arr = np.array(img_out)
    arr[:2, :, 3] = 0
    arr[-2:, :, 3] = 0
    arr[:, :2, 3] = 0
    arr[:, -2:, 3] = 0
    arr[arr[:, :, 3] == 0, :3] = 0
    return Image.fromarray(arr, mode="RGBA")


def write_kotor_tga(img: Image.Image, path: Path) -> None:
    """Write uncompressed 32-bit BGRA TGA (bottom-left origin, descriptor 0x08, TGA v2.0 footer)."""
    rgba = np.array(img.convert("RGBA"), dtype=np.uint8)
    h, w, _ = rgba.shape
    bgra = rgba[::-1, :, [2, 1, 0, 3]]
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
    footer = struct.pack("<II", 0, 0) + b"TRUEVISION-XFILE.\x00"
    path.parent.mkdir(parents=True, exist_ok=True)
    with open(path, "wb") as f:
        f.write(header)
        f.write(bgra.tobytes())
        f.write(footer)


def make_checkerboard(w: int, h: int, tile: int = 12) -> Image.Image:
    ys = (np.arange(h) // tile)[:, None]
    xs = (np.arange(w) // tile)[None, :]
    c = np.where((xs + ys) % 2 == 0, 178, 122).astype(np.uint8)
    rgb = np.stack([c, c, c, np.full_like(c, 255)], axis=-1)
    return Image.fromarray(rgb, mode="RGBA")


def build_contact_sheet(icon: Image.Image, sheet_path: Path) -> None:
    """Generate a multi-scale QA contact sheet (256/64/48/32px, KOTOR frame, silhouette, alpha)."""
    W, H = 980, 560
    sheet = Image.new("RGBA", (W, H), (14, 22, 24, 255))
    draw = ImageDraw.Draw(sheet)

    try:
        font_hdr = ImageFont.truetype("consola.ttf", 16)
        font_sm = ImageFont.truetype("consola.ttf", 13)
    except OSError:
        font_hdr = ImageFont.load_default()
        font_sm = ImageFont.load_default()

    draw.text((20, 14), "CANTINA BRAWLER FEAT ICON QA SHEET  //  pr_feat_brawler.{png,tga}", fill=(165, 232, 210, 255), font=font_hdr)

    x0, y0 = 20, 52
    draw.rectangle([x0 - 2, y0 - 2, x0 + 258, y0 + 258], fill=(10, 24, 26, 255), outline=(44, 140, 120, 255), width=2)
    sheet.alpha_composite(icon, (x0, y0))
    draw.text((x0, y0 + 264), "256px Master (KOTOR II Dark UI)", fill=(185, 225, 215, 255), font=font_sm)

    x1 = 300
    cb = make_checkerboard(256, 256, 16)
    draw.rectangle([x1 - 2, y0 - 2, x1 + 258, y0 + 258], outline=(80, 100, 104, 255), width=2)
    sheet.alpha_composite(cb, (x1, y0))
    sheet.alpha_composite(icon, (x1, y0))
    draw.text((x1, y0 + 264), "256px Alpha Checkerboard", fill=(185, 225, 215, 255), font=font_sm)

    x2 = 580
    arr = np.array(icon)
    sil = np.zeros_like(arr)
    sil[:, :, 0] = 240
    sil[:, :, 1] = 246
    sil[:, :, 2] = 244
    sil[:, :, 3] = arr[:, :, 3]
    sil_img = Image.fromarray(sil, mode="RGBA")
    draw.rectangle([x2 - 2, y0 - 2, x2 + 258, y0 + 258], fill=(8, 12, 14, 255), outline=(80, 100, 104, 255), width=2)
    sheet.alpha_composite(sil_img, (x2, y0))
    draw.text((x2, y0 + 264), "Pure Silhouette Readability", fill=(185, 225, 215, 255), font=font_sm)

    row_y = 354
    draw.text((20, row_y - 24), "Multi-Scale In-Menu Preview (KOTOR II Teal Feat Frame + Light Ground):", fill=(165, 232, 210, 255), font=font_sm)

    cx = 24
    for sz in (64, 48, 32):
        frame = int(round(sz / 0.8))
        pad = (frame - sz) // 2
        draw.rectangle(
            [cx, row_y, cx + frame, row_y + frame],
            fill=(14, 46, 44, 255),
            outline=(68, 206, 174, 255),
            width=2,
        )
        draw.rectangle(
            [cx + 3, row_y + 3, cx + frame - 3, row_y + frame - 3],
            outline=(28, 102, 92, 255),
            width=1,
        )
        scaled = icon.resize((sz, sz), Image.Resampling.LANCZOS)
        sheet.alpha_composite(scaled, (cx + pad, row_y + pad))
        draw.text((cx, row_y + frame + 6), f"{sz}px (UI)", fill=(185, 225, 215, 255), font=font_sm)
        cx += frame + 26

    cx += 18
    for sz in (64, 48, 32):
        box = sz + 14
        draw.rectangle([cx, row_y, cx + box, row_y + box], fill=(224, 226, 222, 255), outline=(120, 128, 126, 255), width=1)
        scaled = icon.resize((sz, sz), Image.Resampling.LANCZOS)
        sheet.alpha_composite(scaled, (cx + 7, row_y + 7))
        draw.text((cx, row_y + box + 6), f"{sz}px (Lt)", fill=(185, 225, 215, 255), font=font_sm)
        cx += box + 20

    border_max = int(
        max(
            arr[0, :, 3].max(),
            arr[-1, :, 3].max(),
            arr[:, 0, 3].max(),
            arr[:, -1, 3].max(),
        )
    )
    cov = float((arr[:, :, 3] > 24).mean() * 100.0)
    mx = 650
    draw.rectangle([mx, row_y, W - 20, row_y + 110], fill=(10, 28, 30, 255), outline=(44, 140, 120, 255), width=1)
    draw.text((mx + 12, row_y + 10), "QA TELEMETRY", fill=(130, 230, 198, 255), font=font_sm)
    draw.text((mx + 12, row_y + 32), f"Resolution:    {icon.width}x{icon.height} RGBA", fill=(210, 232, 226, 255), font=font_sm)
    draw.text((mx + 12, row_y + 52), f"Border Alpha:  {border_max}/255 (PASS)", fill=(140, 245, 165, 255), font=font_sm)
    draw.text((mx + 12, row_y + 72), f"Opaque Fill:   {cov:.1f}%", fill=(210, 232, 226, 255), font=font_sm)

    sheet_path.parent.mkdir(parents=True, exist_ok=True)
    sheet.convert("RGB").save(sheet_path)


def verify_outputs(png_path: Path, tga_path: Path) -> None:
    png_arr = np.array(Image.open(png_path).convert("RGBA"))
    tga_arr = np.array(Image.open(tga_path).convert("RGBA"))
    assert png_arr.shape == (OUT_RES, OUT_RES, 4), f"bad PNG shape {png_arr.shape}"
    assert tga_arr.shape == (OUT_RES, OUT_RES, 4), f"bad TGA shape {tga_arr.shape}"
    mismatches = int(np.sum(np.any(png_arr != tga_arr, axis=-1)))
    border_max = int(
        max(
            png_arr[0, :, 3].max(),
            png_arr[-1, :, 3].max(),
            png_arr[:, 0, 3].max(),
            png_arr[:, -1, 3].max(),
        )
    )
    cov = float((png_arr[:, :, 3] > 24).mean() * 100.0)
    print(
        f"pr_feat_brawler verified: {OUT_RES}x{OUT_RES} RGBA, "
        f"border_max_alpha={border_max}/255, PNG<->TGA mismatches={mismatches}/65536, "
        f"opaque_coverage={cov:.1f}%"
    )
    assert border_max == 0, f"border_max_alpha must be 0, got {border_max}"
    assert mismatches == 0, f"PNG<->TGA pixel mismatch count: {mismatches}"


def main() -> None:
    ap = argparse.ArgumentParser(description="Build Cantina Brawler rugged fist feat icon.")
    ap.add_argument("--out-dir", type=Path, default=DEFAULT_PACK_UI, help="Output directory for pr_feat_brawler.{png,tga}")
    ap.add_argument("--sheet", type=Path, default=None, help="Optional QA contact sheet PNG path")
    args = ap.parse_args()

    icon = render_brawler_fist(MASTER_RES)
    args.out_dir.mkdir(parents=True, exist_ok=True)
    png_path = args.out_dir / "pr_feat_brawler.png"
    tga_path = args.out_dir / "pr_feat_brawler.tga"
    icon.save(png_path, format="PNG")
    write_kotor_tga(icon, tga_path)
    verify_outputs(png_path, tga_path)
    if args.sheet is not None:
        build_contact_sheet(icon, args.sheet)
        print(f"Contact sheet written to {args.sheet}")


if __name__ == "__main__":
    main()
