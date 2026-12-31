#!/usr/bin/env python3
"""Build Project Redemption's sculpted 'Tactical Precognition' (0x10f) feat icon (`pr_feat_tact_prec`).

Signature feat icon for Mikal (Disciple): 3951 BBY Old Republic forged antique-bronze ocular
targeting astrolabe housing a luminous cyan-ice Force-precognition reticle iris and four riveted
cardinal compass-sight brackets.

Generates (inside `<repo>/pack/ui/` by default, or `--out-dir`):
  - pack/ui/pr_feat_tact_prec.png  (256x256 RGBA master)
  - pack/ui/pr_feat_tact_prec.tga  (256x256 uncompressed 32-bit BGRA, KOTOR II spec)
  - Optional multi-scale QA contact sheet (--sheet <path>) showing 256/64/48/32px,
    KOTOR II feat-frame preview, dark/light/checkerboard alpha checks, and pure silhouette.

Pure numpy + Pillow procedural 1024x1024 analytical SDF + multi-layer 2.5D heightfield PBR
renderer -> 4x Lanczos downsampled to 256x256 with border_max_alpha == 0/255 and
0/65,536 PNG<->TGA pixel mismatches.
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

DEFAULT_PACK_UI = Path(__file__).resolve().parents[2] / "pack" / "ui"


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
    pax = px - ax
    pay = py - ay
    bax = bx - ax
    bay = by - ay
    denom = bax * bax + bay * bay + 1e-12
    t = clamp01((pax * bax + pay * bay) / denom)
    dx = pax - bax * t
    dy = pay - bay * t
    return np.sqrt(dx * dx + dy * dy + 1e-12), t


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


def sd_vesica(px: np.ndarray, py: np.ndarray, rx: float, ry: float) -> np.ndarray:
    """Horizontal pointed almond / ocular lens SDF of half-width `rx` and half-height `ry`."""
    # Exact intersection of two circles of radius R centered at (0, +d) and (0, -d)
    # where R - d = ry and R^2 - d^2 = rx^2  =>  d = (rx^2 - ry^2) / (2 * ry), R = ry + d
    d = (rx * rx - ry * ry) / (2.0 * ry)
    rad = ry + d
    c1 = np.sqrt(px * px + (py - d) ** 2 + 1e-12) - rad
    c2 = np.sqrt(px * px + (py + d) ** 2 + 1e-12) - rad
    return np.maximum(c1, c2)


def fbm_noise(u: np.ndarray, v: np.ndarray, seed: int = 19) -> np.ndarray:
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


def pitched_relief(sd: np.ndarray, bevel_w: float, crown: float, roof_pow: float = 0.58) -> np.ndarray:
    depth = np.maximum(-sd, 0.0)
    ramp = clamp01(depth / (bevel_w + 1e-12))
    return crown * (ramp ** roof_pow)


def render_tactical_precognition(res: int = MASTER_RES) -> Image.Image:
    """Sculpt a 3951 BBY Republic bronze-and-gunmetal Force Precognition tactical ocular reticle."""
    lin = np.linspace(-1.0, 1.0, res, dtype=np.float32)
    gx, gy = np.meshgrid(lin, lin)

    # Frame comfortably inside safe transparent margin (border_max_alpha == 0!)
    scale = 1.02
    u = gx * scale
    v = gy * scale
    r = np.sqrt(u * u + v * v + 1e-12)
    ang = np.arctan2(v, u)

    n_coarse = fbm_noise(u * 2.4, v * 2.4, seed=401)
    n_fine = fbm_noise(u * 8.5, v * 8.5, seed=509)
    n_patina = fbm_noise(u * 3.8 + 0.7, v * 3.8 - 0.5, seed=617)
    brushed = fbm_noise(u * 24.0 + v * 3.0, v * 3.2, seed=727)
    radial_brush = np.sin(ang * 48.0 + n_fine * 1.4) * 0.5 + 0.5

    # Honest field wear micro-scratches across bronze compass housings
    scratches = np.zeros_like(u)
    for ax, ay, bx, by, ws, amp in [
        (-0.62, -0.18, -0.44, -0.05, 0.0075, 0.90),
        (0.36, -0.34, 0.52, -0.22, 0.0070, 0.85),
        (-0.22, 0.42, -0.06, 0.54, 0.0070, 0.80),
        (0.45, 0.16, 0.62, 0.04, 0.0075, 0.85),
        (-0.08, -0.68, 0.06, -0.52, 0.0065, 0.75),
    ]:
        ds, _ = sd_segment(u, v, ax, ay, bx, by)
        scratches = np.maximum(scratches, amp * (1.0 - smoothstep(0.0, ws, ds)))

    # =========================================================================
    # LAYER 1 (BACK): Hammered Gunmetal Backing Shield + Upper/Lower Foresight Arcs
    # =========================================================================
    # Subtle octagonal tactical backplate behind the ocular shell for solid iconic silhouette
    back_octa = []
    for k in range(8):
        a = math.radians(22.5 + k * 45.0)
        rx_o = 0.64 if abs(math.cos(a)) > 0.6 else 0.56
        ry_o = 0.56 if abs(math.sin(a)) > 0.6 else 0.50
        back_octa.append((math.cos(a) * rx_o, math.sin(a) * ry_o))
    sd_backplate = sd_polygon(u, v, back_octa) - 0.025

    # Sweeping vertical & horizontal bronze cardinal compass-reticle spires (bold 4-point star!)
    top_spire = [(-0.115, -0.40), (0.0, -0.84), (0.115, -0.40), (0.068, -0.32), (-0.068, -0.32)]
    bot_spire = [(-0.115, 0.40), (0.0, 0.84), (0.115, 0.40), (0.068, 0.32), (-0.068, 0.32)]
    left_spire = [(-0.56, -0.105), (-0.88, 0.0), (-0.56, 0.105), (-0.46, 0.068), (-0.46, -0.068)]
    right_spire = [(0.56, -0.105), (0.88, 0.0), (0.56, 0.105), (0.46, 0.068), (0.46, -0.068)]
    sd_spires = np.minimum(
        np.minimum(sd_polygon(u, v, top_spire) - 0.010, sd_polygon(u, v, bot_spire) - 0.010),
        np.minimum(sd_polygon(u, v, left_spire) - 0.010, sd_polygon(u, v, right_spire) - 0.010),
    )

    # Four diagonal secondary astrolabe corner lugs (breaks circular symmetry cleanly!)
    sd_diag_lugs = np.full_like(u, 1e9)
    for k in range(4):
        a = math.radians(45.0 + k * 90.0)
        ca, sa = math.cos(a), math.sin(a)
        sd_l = sd_rounded_box(u, v, ca * 0.56, sa * 0.52, 0.11, 0.052, 0.016, angle=-a)
        sd_diag_lugs = np.minimum(sd_diag_lugs, sd_l)

    h_back = (
        0.16
        + pitched_relief(sd_backplate, 0.09, 0.18, 0.62)
        + 0.010 * n_fine
        - 0.015 * scratches
    )
    # Recessed concentric tactical range-ring tracks etched on dark gunmetal backplate
    track_r = np.abs(r - 0.46)
    track_groove = 1.0 - smoothstep(0.008, 0.022, track_r)
    h_back -= 0.032 * track_groove * smoothstep(0.01, -0.02, sd_backplate)

    # Bold pitched-roof height on cardinal spires (razor-sharp central ridge crest!)
    spire_crest_v = np.maximum(0.0, 1.0 - np.abs(u) / 0.115) * (np.abs(v) > 0.34).astype(np.float32)
    spire_crest_h = np.maximum(0.0, 1.0 - np.abs(v) / 0.105) * (np.abs(u) > 0.48).astype(np.float32)
    h_spires = (
        0.34
        + pitched_relief(sd_spires, 0.068, 0.30, 0.50)
        + 0.095 * np.maximum(spire_crest_v, spire_crest_h) * smoothstep(0.01, -0.015, sd_spires)
        + 0.012 * brushed
        - 0.032 * scratches
    )
    h_diag = 0.28 + pitched_relief(sd_diag_lugs, 0.045, 0.20, 0.52) + 0.010 * brushed

    # =========================================================================
    # LAYER 2 (HERO FRAME): Pointed Almond Force-Sight Ocular Bezel (Burnished Bronze)
    # =========================================================================
    sd_eye_outer = sd_vesica(u, v, 0.78, 0.46)
    sd_eye_inner = sd_vesica(u, v, 0.62, 0.345)
    sd_ocular_frame = np.maximum(sd_eye_outer, -sd_eye_inner)

    # Secondary chiseled brow-arch plates reinforcing top & bottom lids (Jedi Sentinel / Republic craft)
    sd_brow_arc = np.maximum(sd_vesica(u, v, 0.80, 0.49), -sd_vesica(u, v, 0.71, 0.40))
    sd_brow_arc = np.maximum(sd_brow_arc, -(np.abs(v) - 0.175))

    # Crisp central ridge crest running along the midpoint of the almond ocular bezel
    eye_mid_band = np.abs(sd_eye_outer + 0.060)
    eye_ridge = (1.0 - smoothstep(0.0, 0.055, eye_mid_band)) * smoothstep(0.008, -0.012, sd_ocular_frame)

    h_ocular = (
        0.48
        + pitched_relief(sd_ocular_frame, 0.062, 0.32, 0.52)
        + 0.090 * eye_ridge
        + 0.012 * brushed
        - 0.035 * scratches
    )
    h_brow = (
        0.54
        + pitched_relief(sd_brow_arc, 0.040, 0.22, 0.50)
        + 0.010 * brushed
        - 0.025 * scratches
    )

    # Four machined dome rivets anchoring the ocular frame corners & diagonal lugs
    sd_rivets = np.full_like(u, 1e9)
    for rx_p, ry_p in [(-0.46, -0.25), (0.46, -0.25), (-0.46, 0.25), (0.46, 0.25), (0.0, -0.58), (0.0, 0.58), (-0.67, 0.0), (0.67, 0.0)]:
        dr = np.sqrt((u - rx_p) ** 2 + (v - ry_p) ** 2 + 1e-12) - 0.030
        sd_rivets = np.minimum(sd_rivets, dr)
    h_rivets = 0.72 + pitched_relief(sd_rivets, 0.028, 0.16, 0.48)

    # =========================================================================
    # LAYER 3 (RECESSED CAVITY): Deep Dark Tactical Lens Bowl + Vernier Gimbal Ring
    # =========================================================================
    sd_cavity = sd_eye_inner
    cavity_bowl = np.sqrt(np.maximum(1.0 - (u / 0.64) ** 2 - (v / 0.37) ** 2, 0.0))
    h_cavity = 0.10 + 0.14 * cavity_bowl

    # Sculpted inner bronze-steel circular gimbal ring framing the glowing precognition iris!
    sd_gimbal = np.abs(r - 0.295) - 0.038
    sd_gimbal = np.maximum(sd_gimbal, sd_eye_inner - 0.010)
    # Crisp 24-tick machined vernier notches around the gimbal ring
    tick_wave = np.cos(ang * 24.0)
    vernier_notch = smoothstep(0.68, 0.92, tick_wave) * (np.abs(r - 0.295) < 0.026).astype(np.float32)
    h_gimbal = (
        0.54
        + pitched_relief(sd_gimbal, 0.034, 0.24, 0.50)
        - 0.045 * vernier_notch
        + 0.010 * radial_brush
    )

    # Four razor-sharp inward targeting chevron pointers biting across the gimbal toward the pupil!
    sd_reticle_bars = np.full_like(u, 1e9)
    for ax, ay, bx, by, w_b in [
        (0.0, -0.44, 0.0, -0.145, 0.022),
        (0.0, 0.44, 0.0, 0.145, 0.022),
        (-0.56, 0.0, -0.155, 0.0, 0.022),
        (0.56, 0.0, 0.155, 0.0, 0.022),
    ]:
        ds, _ = sd_segment(u, v, ax, ay, bx, by)
        sd_reticle_bars = np.minimum(sd_reticle_bars, ds - w_b)
    sd_reticle_bars = np.maximum(sd_reticle_bars, sd_eye_outer + 0.02)
    h_reticle_bars = 0.68 + pitched_relief(sd_reticle_bars, 0.020, 0.16, 0.48)

    # Twin recessed tactical flank brackets inside left/right ocular sclera
    sd_flanks = np.full_like(u, 1e9)
    for sgn in (-1.0, 1.0):
        # Bracket chevron pointing inward toward the iris
        s1, _ = sd_segment(u, v, sgn * 0.48, -0.11, sgn * 0.40, 0.0)
        s2, _ = sd_segment(u, v, sgn * 0.40, 0.0, sgn * 0.48, 0.11)
        sd_flanks = np.minimum(sd_flanks, np.minimum(s1, s2) - 0.017)
    sd_flanks = np.maximum(sd_flanks, sd_eye_inner + 0.015)
    h_flanks = 0.36 + pitched_relief(sd_flanks, 0.016, 0.12, 0.50)

    # =========================================================================
    # LAYER 4 (FOCAL CORE): Luminous Cyan-Ice Force-Precognition Holographic Iris
    # =========================================================================
    sd_iris = r - 0.238
    iris_dome = np.sqrt(np.maximum(1.0 - (r / 0.245) ** 2, 0.0))
    # Concentric precision holographic reticle rings + diamond inner pupil sight!
    d_inner_ring = np.abs(r - 0.155)
    d_diamond = np.abs((np.abs(u) + np.abs(v)) - 0.145)
    d_pupil = r - 0.058
    iris_lines = clamp01(
        (1.0 - smoothstep(0.004, 0.018, d_inner_ring)) * 0.90
        + (1.0 - smoothstep(0.004, 0.018, d_diamond)) * 0.92
        + (1.0 - smoothstep(0.000, 0.014, np.abs(r - 0.088))) * 0.85
    )
    h_iris = (
        0.30
        + 0.26 * iris_dome * smoothstep(0.01, -0.02, sd_iris)
        + 0.035 * iris_lines * smoothstep(0.01, -0.02, sd_iris)
        - 0.060 * (1.0 - smoothstep(-0.01, 0.01, d_pupil))
    )

    # =========================================================================
    # COMPOSITE Z-BUFFER, MATERIAL IDs & DEEP CONTACT AO
    # =========================================================================
    # Material IDs:
    #   1 = hammered blackened gunmetal iron (backplate, diagonal lugs, tactical casing)
    #   2 = dark recessed sapphire-slate optical lens cavity (inside almond eye)
    #   3 = forged weathered Republic antique bronze (ocular bezel, cardinal spires, rivets, brows)
    #   4 = brushed satin steel-pewter (gimbal vernier ring, targeting reticle bars, flank chevrons)
    #   5 = luminous cyan-ice Force-precognition holo-iris (bloom-safe <= 0.78!)

    sd_total = np.minimum(
        np.minimum(sd_backplate, sd_diag_lugs),
        np.minimum(sd_spires, np.minimum(sd_eye_outer, sd_brow_arc)),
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

    # 1. Backplate + diagonal corner lugs (gunmetal)
    paint_layer(sd_backplate, h_back, 1)
    paint_layer(sd_diag_lugs, h_diag, 1, shadow_radius=0.045, shadow_strength=0.58)
    # 2. Recessed dark optical cavity inside almond lens
    paint_layer(sd_cavity, h_cavity, 2, force_front=True)
    # Deep inner bezel rim shadow cast into the recessed cavity
    cav_rim_sh = (1.0 - smoothstep(0.0, 0.075, -sd_cavity)) * (sd_cavity < 0.0)
    ao *= 1.0 - 0.65 * cav_rim_sh
    # 3. Luminous holographic Force-precognition iris + flank chevrons
    paint_layer(sd_iris, h_iris, 5, shadow_radius=0.036, shadow_strength=0.45, force_front=True)
    paint_layer(sd_flanks, h_flanks, 4, shadow_radius=0.025, shadow_strength=0.50, force_front=True)
    # 4. Cardinal bronze spires + ocular bezel + upper/lower brow reinforcement
    paint_layer(sd_spires, h_spires, 3, shadow_radius=0.055, shadow_strength=0.66)
    paint_layer(sd_ocular_frame, h_ocular, 3, shadow_radius=0.062, shadow_strength=0.72, force_front=True)
    paint_layer(sd_brow_arc, h_brow, 3, shadow_radius=0.040, shadow_strength=0.55, force_front=True)
    # 5. Inner vernier gimbal ring + 4 razor targeting reticle pointers + corner rivets
    paint_layer(sd_gimbal, h_gimbal, 4, shadow_radius=0.045, shadow_strength=0.68, force_front=True)
    paint_layer(sd_reticle_bars, h_reticle_bars, 4, shadow_radius=0.032, shadow_strength=0.60, force_front=True)
    paint_layer(sd_rivets, h_rivets, 3, shadow_radius=0.028, shadow_strength=0.55, force_front=True)

    # Darken battle scratches on metal housings
    ao *= 1.0 - 0.50 * scratches * ((mat == 1) | (mat == 3) | (mat == 4))

    # =========================================================================
    # SURFACE NORMALS & CURVATURE FROM SCULPTED HEIGHTFIELD
    # =========================================================================
    grad_y, grad_x = np.gradient(height)
    normal_gain = 50.0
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
    convex = clamp01(-lap * 88.0)
    cavity = clamp01(lap * 102.0)
    ao = clamp01(ao * (1.0 - 0.52 * cavity))

    # =========================================================================
    # RICH 3951 BBY OLD REPUBLIC LINEAR PBR MATERIALS + BLOOM-SAFE HOLO RETICLE
    # =========================================================================
    albedo_r = np.zeros_like(u)
    albedo_g = np.zeros_like(u)
    albedo_b = np.zeros_like(u)
    metallic = np.zeros_like(u)
    roughness = np.full_like(u, 0.50)

    # Mat 1: Hammered blackened gunmetal iron casing
    m1 = mat == 1
    var1 = 0.84 + 0.16 * brushed + 0.12 * n_coarse
    albedo_r = np.where(m1, 0.145 * var1, albedo_r)
    albedo_g = np.where(m1, 0.165 * var1, albedo_g)
    albedo_b = np.where(m1, 0.195 * var1, albedo_b)
    metallic = np.where(m1, 0.84, metallic)
    roughness = np.where(m1, 0.34, roughness)

    # Mat 2: Deep dark sapphire-teal optical chamber (gives razor contrast behind cyan iris!)
    m2 = mat == 2
    cav_glow = np.exp(-((r - 0.24) / 0.16) ** 2) * 0.42
    albedo_r = np.where(m2, 0.030 + 0.025 * cav_glow, albedo_r)
    albedo_g = np.where(m2, 0.085 + 0.085 * cav_glow, albedo_g)
    albedo_b = np.where(m2, 0.115 + 0.110 * cav_glow, albedo_b)
    metallic = np.where(m2, 0.12, metallic)
    roughness = np.where(m2, 0.28, roughness)

    # Mat 3: Weathered forged Republic antique bronze (matching pr_feat_brawler family warmth!)
    m3 = mat == 3
    pat = clamp01(0.5 + 0.5 * n_patina)
    mvar3 = 0.86 + 0.15 * brushed + 0.12 * n_coarse
    edge3 = clamp01(convex * 0.82 + scratches * 0.95)
    albedo_r = np.where(m3, (0.58 * (1.0 - pat * 0.26) + 0.32 * edge3) * mvar3, albedo_r)
    albedo_g = np.where(m3, (0.37 * (1.0 - pat * 0.30) + 0.28 * edge3) * mvar3, albedo_g)
    albedo_b = np.where(m3, (0.155 * (1.0 - pat * 0.26) + 0.20 * edge3) * mvar3, albedo_b)
    metallic = np.where(m3, 0.90, metallic)
    roughness = np.where(m3, 0.25 - 0.08 * edge3, roughness)

    # Mat 4: Honed cool Republic brushed steel-pewter (gimbal vernier & targeting pointers)
    m4 = mat == 4
    mvar4 = 0.88 + 0.14 * radial_brush + 0.08 * n_fine
    edge4 = clamp01(convex * 0.85)
    albedo_r = np.where(m4, (0.40 + 0.26 * edge4) * mvar4, albedo_r)
    albedo_g = np.where(m4, (0.46 + 0.26 * edge4) * mvar4, albedo_g)
    albedo_b = np.where(m4, (0.52 + 0.25 * edge4) * mvar4, albedo_b)
    metallic = np.where(m4, 0.88, metallic)
    roughness = np.where(m4, 0.24 - 0.06 * edge4, roughness)

    # Mat 5: Luminous pale cyan-ice Force-precognition holographic iris (rich depth, zero white blow-out!)
    m5 = mat == 5
    iris_fibers = 0.55 + 0.28 * np.sin(ang * 32.0 + r * 28.0) + 0.17 * np.cos(ang * 56.0 - r * 18.0)
    pupil_m = 1.0 - smoothstep(-0.008, 0.012, d_pupil)
    # Warm gold-amber foresight inner diamond sparkle contrasting cool Force cyan iris!
    diamond_hi = 1.0 - smoothstep(0.003, 0.015, d_diamond)
    iris_r = (0.06 + 0.14 * iris_fibers + 0.20 * iris_lines + 0.42 * diamond_hi) * (1.0 - 0.72 * pupil_m)
    iris_g = (0.34 + 0.24 * iris_fibers + 0.28 * iris_lines + 0.24 * diamond_hi) * (1.0 - 0.65 * pupil_m)
    iris_b = (0.46 + 0.26 * iris_fibers + 0.30 * iris_lines - 0.08 * diamond_hi) * (1.0 - 0.58 * pupil_m)
    albedo_r = np.where(m5, clamp01(iris_r), albedo_r)
    albedo_g = np.where(m5, clamp01(iris_g), albedo_g)
    albedo_b = np.where(m5, clamp01(iris_b), albedo_b)
    metallic = np.where(m5, 0.18, metallic)
    roughness = np.where(m5, 0.18, roughness)

    # =========================================================================
    # KOTOR II STUDIO PBR LIGHTING (Matching pr_feat_brawler's Sculpted Lighting!)
    # =========================================================================
    def norm3(x: float, y: float, z: float) -> tuple[float, float, float]:
        l = math.sqrt(x * x + y * y + z * z)
        return x / l, y / l, z / l

    lx1, ly1, lz1 = norm3(-0.60, -0.62, 0.50)  # Warm forged bronze key (upper-left)
    lx2, ly2, lz2 = norm3(0.10, -0.22, 0.97)   # Gentle front fill
    lx3, ly3, lz3 = norm3(0.74, 0.52, 0.42)    # Cool KOTOR cyan-steel rim (lower-right)
    ndv = np.maximum(nz, 0.04)

    def light_contrib(
        lx: float, ly: float, lz: float, col: tuple[float, float, float], spec_boost: float = 1.0
    ) -> tuple[np.ndarray, np.ndarray, np.ndarray]:
        ndl = np.maximum(nx * lx + ny * ly + nz * lz, 0.0)
        hx, hy, hz = lx, ly, lz + 1.0
        hl = math.sqrt(hx * hx + hy * hy + hz * hz)
        hx, hy, hz = hx / hl, hy / hl, hz / hl
        ndh = np.maximum(nx * hx + ny * hy + nz * hz, 0.0)
        f0_r = 0.04 * (1.0 - metallic) + albedo_r * metallic
        f0_g = 0.04 * (1.0 - metallic) + albedo_g * metallic
        f0_b = 0.04 * (1.0 - metallic) + albedo_b * metallic
        shininess = np.clip(2.0 / (roughness * roughness + 0.025) - 2.0, 4.0, 180.0)
        spec_scale = (0.16 + 2.10 * metallic) * (1.0 - 0.70 * roughness) * spec_boost
        spec_lobe = (ndh ** shininess) * spec_scale * ndl
        fresnel = ((1.0 - ndv) ** 4.0) * (0.18 + 0.82 * metallic) * ndl
        diff_w = (1.0 - 0.80 * metallic) * ndl
        return (
            (albedo_r * diff_w + f0_r * (spec_lobe + 0.34 * fresnel)) * col[0],
            (albedo_g * diff_w + f0_g * (spec_lobe + 0.34 * fresnel)) * col[1],
            (albedo_b * diff_w + f0_b * (spec_lobe + 0.34 * fresnel)) * col[2],
        )

    r1, g1, b1 = light_contrib(lx1, ly1, lz1, (1.82, 1.48, 1.04), spec_boost=1.55)
    r2, g2, b2 = light_contrib(lx2, ly2, lz2, (0.34, 0.30, 0.26), spec_boost=0.45)
    r3, g3, b3 = light_contrib(lx3, ly3, lz3, (0.40, 0.88, 1.06), spec_boost=1.45)

    amb = 0.090 * ao
    ao_light = 0.12 + 0.88 * ao
    col_r = albedo_r * amb + (r1 + r2 + r3) * ao_light
    col_g = albedo_g * amb + (g1 + g2 + g3) * ao_light
    col_b = albedo_b * amb + (b1 + b2 + b3) * ao_light

    # Controlled bloom-safe self-illumination strictly on the holographic Force-sight iris + deep ocular pupil
    pupil_dark = 1.0 - smoothstep(0.028, 0.054, r)
    core_pin = np.exp(-(r / 0.016) ** 2)
    em_mask = m5.astype(np.float32)
    iris_lit = 1.0 - 0.82 * pupil_dark
    em_r = em_mask * ((0.08 * iris_fibers + 0.36 * diamond_hi) * iris_lit + 0.42 * core_pin)
    em_g = em_mask * ((0.44 * iris_fibers + 0.40 * iris_lines + 0.24 * diamond_hi) * iris_lit + 0.62 * core_pin)
    em_b = em_mask * ((0.60 * iris_fibers + 0.46 * iris_lines) * iris_lit + 0.68 * core_pin)
    # Deepen ocular pupil core so the precognitive eye locks onto the viewer even at 32px!
    col_r *= 1.0 - 0.72 * pupil_dark * em_mask
    col_g *= 1.0 - 0.68 * pupil_dark * em_mask
    col_b *= 1.0 - 0.56 * pupil_dark * em_mask
    # Soft cyan internal bounce light hitting the inner bevel of the steel gimbal ring
    gimbal_bounce = (mat == 4).astype(np.float32) * np.exp(-np.maximum(r - 0.24, 0.0) / 0.09) * 0.22
    col_r += em_r + gimbal_bounce * 0.16
    col_g += em_g + gimbal_bounce * 0.68
    col_b += em_b + gimbal_bounce * 0.84

    # Chiseled bronze & steel edge micro-glint
    metal_mask = ((mat == 3) | (mat == 4)) & (sd_total < 0.0)
    glint = np.where(metal_mask, convex * 0.58 + scratches * 0.44, 0.0) * (0.22 + 0.78 * ao)
    col_r += np.where(mat == 3, glint * 1.12, glint * 0.68)
    col_g += np.where(mat == 3, glint * 0.76, glint * 0.80)
    col_b += np.where(mat == 3, glint * 0.36, glint * 0.92)

    rim_graze = ((1.0 - ndv) ** 2.6) * clamp01(nx * 0.70 + ny * 0.52) * (0.25 + 0.75 * ao)
    col_r += rim_graze * 0.14
    col_g += rim_graze * 0.36
    col_b += rim_graze * 0.44

    # =========================================================================
    # CRISP OBSIDIAN-IRON BEVEL OUTLINE (Zero fuzzy sticker glow, border alpha = 0!)
    # =========================================================================
    aa = 2.0 / res
    body_mask = 1.0 - smoothstep(-aa, aa, sd_total)

    outline_w = 0.022
    outline_mask = (1.0 - smoothstep(outline_w - aa, outline_w + aa, sd_total)) * (1.0 - body_mask)

    border_dist = np.minimum(1.0 - np.abs(gx), 1.0 - np.abs(gy))
    safe_margin = smoothstep(0.045, 0.115, border_dist)
    rim_sd = np.maximum(sd_total - outline_w, 0.0)
    subtle_aura = np.exp(-rim_sd / 0.022) * 0.24 * (1.0 - body_mask) * safe_margin

    inner_edge = 1.0 - smoothstep(-0.026, 0.0, sd_total)
    edge_shade = 0.54 + 0.46 * inner_edge
    col_r *= edge_shade
    col_g *= edge_shade
    col_b *= edge_shade

    def aces_srgb(c: np.ndarray) -> np.ndarray:
        x = np.maximum(c * 1.12, 0.0)
        tm = (x * (2.51 * x + 0.03)) / (x * (2.43 * x + 0.59) + 0.14)
        tm = clamp01(tm)
        return np.where(tm <= 0.0031308, tm * 12.92, 1.055 * (tm ** (1.0 / 2.4)) - 0.055)

    col_r = clamp01(aces_srgb(col_r))
    col_g = clamp01(aces_srgb(col_g))
    col_b = clamp01(aces_srgb(col_b))

    # Premultiplied composite: subtle cyan-bronze aura -> crisp dark iron outline -> sculpted astrolabe
    out_r = 0.22 * subtle_aura
    out_g = 0.62 * subtle_aura
    out_b = 0.72 * subtle_aura
    out_a = subtle_aura

    ol_r, ol_g, ol_b = 0.048, 0.045, 0.048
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

    draw.text(
        (20, 14),
        "TACTICAL PRECOGNITION (0x10f) FEAT ICON QA SHEET  //  pr_feat_tact_prec.{png,tga}",
        fill=(165, 232, 210, 255),
        font=font_hdr,
    )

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
    draw.text(
        (20, row_y - 24),
        "Multi-Scale In-Menu Preview (KOTOR II Teal Feat Frame + Light Ground):",
        fill=(165, 232, 210, 255),
        font=font_sm,
    )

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
        f"pr_feat_tact_prec verified: {OUT_RES}x{OUT_RES} RGBA, "
        f"border_max_alpha={border_max}/255, PNG<->TGA mismatches={mismatches}/65536, "
        f"opaque_coverage={cov:.1f}%"
    )
    assert border_max == 0, f"border_max_alpha must be 0, got {border_max}"
    assert mismatches == 0, f"PNG<->TGA pixel mismatch count: {mismatches}"


def main() -> None:
    ap = argparse.ArgumentParser(description="Build Tactical Precognition (0x10f) sculpted feat icon.")
    ap.add_argument("--out-dir", type=Path, default=DEFAULT_PACK_UI, help="Output directory for pr_feat_tact_prec.{png,tga}")
    ap.add_argument("--sheet", type=Path, default=None, help="Optional QA contact sheet PNG path")
    args = ap.parse_args()

    icon = render_tactical_precognition(MASTER_RES)
    args.out_dir.mkdir(parents=True, exist_ok=True)
    png_path = args.out_dir / "pr_feat_tact_prec.png"
    tga_path = args.out_dir / "pr_feat_tact_prec.tga"
    icon.save(png_path, format="PNG")
    write_kotor_tga(icon, tga_path)
    verify_outputs(png_path, tga_path)
    if args.sheet is not None:
        build_contact_sheet(icon, args.sheet)
        print(f"Contact sheet written to {args.sheet}")


if __name__ == "__main__":
    main()
