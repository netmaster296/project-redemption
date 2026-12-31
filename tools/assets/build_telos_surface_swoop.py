#!/usr/bin/env python3
"""
Project Redemption — Telos IV Surface Mercenary Heavy Assault Swoop (`pr_tel_surf_swoop.glb`)
(Blender 4.5 CPU-only `-t 4` + NumPy, 100% Clean-Room Procedural PBR, `extras.odyssey_z_up = true`)

Designed for Deliverable 5 (`231tel` Mercenary Camp Swoop Bike Drive-By Attacks):
  - Native KOTOR II Odyssey `+Z-up`, `-Y-forward` (canonical Odyssey prop/vehicle front matching
    `meshscope --front-arrow`: nose, headlamp & twin repeating laser cannons point `-Y`;
    hollow tri-nozzle afterburners & sculpted ribbed V-tail fins face `+Y`), grounded cleanly
    at `Z = 0.0` on forged landing skids.
  - Dimensions: ~4.52 m long (`Y = -2.44..+2.08`), ~1.60 m wide (`X = -0.80..+0.80`),
    ~1.22 m tall (`Z = 0.00..+1.22`).
  - Exact gameplay anchor coordinates mirrored in `engine/render/src/swoop_driveby.rs`:
      * Rider saddle seat anchor:  `(0.00, +0.34, 0.58)` (open straddle waist, zero thigh clipping)
      * Handlebar grip centers:    `(-0.34, -0.15, 0.98)`, `(+0.34, -0.15, 0.98)`
      * Protruding footpeg plates: `(-0.46, +0.04, 0.24)`, `(+0.46, +0.04, 0.24)`
      * Twin laser cannon muzzles: `(-0.46, -2.38, 0.42)`, `(+0.46, -2.38, 0.42)`
      * Rear tri-thruster nozzles: `(0.00, +2.06, 0.54)`, `(-0.44, +1.76, 0.48)`, `(+0.44, +1.76, 0.48)`
      * Ventral repulsor pads:     `(0.00, -1.02, 0.14)`, `(0.00, +0.84, 0.14)`
  - 10 rich procedural PBR materials (Albedo + Normal + ORM [R=AO, G=Roughness, B=Metallic] + Emissive),
    including true translucent `BLEND` smoked ballistic windscreen revealing the backlit Aurebesh
    cockpit console, battle-worn desaturated oxblood/khaki mercenary durasteel armor, sculpted
    ribbed airfoil fins, shrouded cannon cooling jackets, bloom-safe peak RGB <= 212/255,
    0 flipped UV triangles, 0 red backfaces.

Usage:
  "C:\\Program Files\\Blender Foundation\\Blender 4.5\\blender.exe" --background -t 4 ^
      --python tools/assets/build_telos_surface_swoop.py -- ^
      --out "C:\\Users\\Jack\\project-redemption\\pack\\models\\pr_tel_surf_swoop.glb"
"""
from __future__ import annotations

import argparse
import math
import sys
import tempfile
from pathlib import Path

import bmesh
import bpy
import numpy as np
from mathutils import Euler, Matrix, Vector

_ASSETS_DIR = str(Path(__file__).resolve().parent)
if _ASSETS_DIR not in sys.path:
    sys.path.insert(0, _ASSETS_DIR)

from build_env_pbr_lib import (  # noqa: E402
    add_beveled_box,
    add_cylinder,
    add_lathe,
    add_louver_vent,
    add_quad_panel,
    add_swept_polyline,
    add_tapered_box,
    add_torus_ring,
    add_tube_between,
    auto_box_uv,
    brushed_noise,
    clear_scene,
    ensure_positive_uvs,
    export_odyssey_glb,
    fbm,
    height_to_normal,
    make_pbr_mat,
    render_aurebesh_text,
)


# ---------------------------------------------------------------------------
# Procedural Weathered Star Wars PBR Texture Generators (Zero Flat/Toy Colors!)
# ---------------------------------------------------------------------------

def _add_scratches(h: int, w: int, seed: int, count: int = 240) -> np.ndarray:
    """Generates crisp fine linear directional metal wear & shrapnel scratches."""
    rng = np.random.default_rng(seed)
    canvas = np.zeros((h, w), dtype=np.float32)
    yy, xx = np.mgrid[0:h, 0:w].astype(np.float32)
    for _ in range(count):
        x0 = rng.uniform(0, w)
        y0 = rng.uniform(0, h)
        ang = rng.uniform(-0.32, 0.32) + (math.pi * 0.5 if rng.random() < 0.25 else 0.0)
        length = rng.uniform(18.0, 110.0)
        x1 = x0 + math.cos(ang) * length
        y1 = y0 + math.sin(ang) * length
        pad = 3
        ix0 = max(0, int(min(x0, x1)) - pad)
        ix1 = min(w, int(max(x0, x1)) + pad + 1)
        iy0 = max(0, int(min(y0, y1)) - pad)
        iy1 = min(h, int(max(y0, y1)) + pad + 1)
        if ix1 <= ix0 or iy1 <= iy0:
            continue
        sub_x = xx[iy0:iy1, ix0:ix1]
        sub_y = yy[iy0:iy1, ix0:ix1]
        vx, vy = x1 - x0, y1 - y0
        l2 = vx * vx + vy * vy + 1e-6
        t = np.clip(((sub_x - x0) * vx + (sub_y - y0) * vy) / l2, 0.0, 1.0)
        d = np.sqrt((sub_x - (x0 + t * vx)) ** 2 + (sub_y - (y0 + t * vy)) ** 2)
        val = np.clip(1.0 - d / rng.uniform(0.9, 1.7), 0.0, 1.0) * rng.uniform(0.42, 0.96)
        np.maximum(canvas[iy0:iy1, ix0:ix1], val, out=canvas[iy0:iy1, ix0:ix1])
    return canvas


def build_armor_textures(size: int = 1024) -> tuple[np.ndarray, np.ndarray, np.ndarray]:
    """Battle-worn Telos mercenary military durasteel armor: weathered olive-gunmetal slate plates,
    desaturated oxblood crimson & faded desert-khaki tactical markings heavily chipped at bevels,
    carbon exhaust soot streaks, seam grime, rivets, and bare brushed-steel edge wear."""
    h = w = size
    yy, xx = np.mgrid[0:h, 0:w].astype(np.float32)
    u = xx / w
    v = yy / h

    pat = fbm(h, w, seed=7101, octaves=5)
    fine = fbm(h, w, seed=7102, octaves=4)
    br = brushed_noise(h, w, seed=7103, horiz=True)
    soot_n = fbm(h, w, seed=7104, octaves=5)
    scratches = _add_scratches(h, w, seed=7105, count=340)

    height = np.full((h, w), 0.62, dtype=np.float32)
    edge_wear = np.zeros((h, w), dtype=np.float32)
    ao = np.ones((h, w), dtype=np.float32)

    seams_u = [0.0, 0.25, 0.50, 0.78, 1.0]
    seams_v = [0.0, 0.22, 0.52, 0.76, 1.0]
    seam_w = 0.0048
    wear_w = 0.026
    for su in seams_u:
        d = np.minimum(np.abs(u - su), 1.0 - np.abs(u - su))
        seam_m = np.clip(1.0 - d / seam_w, 0.0, 1.0)
        height -= seam_m * 0.38
        ao *= 1.0 - seam_m * 0.52
        near_m = np.clip(1.0 - np.abs(d - seam_w * 1.5) / wear_w, 0.0, 1.0)
        edge_wear = np.maximum(edge_wear, near_m * np.clip((pat - 0.28) * 2.7, 0.0, 1.0))
    for sv in seams_v:
        d = np.minimum(np.abs(v - sv), 1.0 - np.abs(v - sv))
        seam_m = np.clip(1.0 - d / seam_w, 0.0, 1.0)
        height -= seam_m * 0.38
        ao *= 1.0 - seam_m * 0.52
        near_m = np.clip(1.0 - np.abs(d - seam_w * 1.5) / wear_w, 0.0, 1.0)
        edge_wear = np.maximum(edge_wear, near_m * np.clip((pat - 0.30) * 2.6, 0.0, 1.0))

    # Recessed armor rivets & subtle per-panel tonal variation
    for i in range(len(seams_u) - 1):
        u0, u1 = seams_u[i], seams_u[i + 1]
        for j in range(len(seams_v) - 1):
            v0, v1 = seams_v[j], seams_v[j + 1]
            plate_m = (u >= u0) & (u < u1) & (v >= v0) & (v < v1)
            height[plate_m] += ((i * 3 + j * 5) % 4 - 1.5) * 0.030
            for ru in (u0 + 0.024, u1 - 0.024):
                for rv in (v0 + 0.024, v1 - 0.024):
                    dr = np.sqrt((u - ru) ** 2 + (v - rv) ** 2)
                    ring = np.clip(1.0 - np.abs(dr - 0.0065) / 0.0026, 0.0, 1.0)
                    cap = np.clip(1.0 - dr / 0.0052, 0.0, 1.0)
                    height -= ring * 0.16
                    height += cap * 0.12
                    ao *= 1.0 - ring * 0.36

    height += (br - 0.5) * 0.065 + (fine - 0.5) * 0.045 - scratches * 0.11
    height = np.clip(height, 0.0, 1.0)

    # Battle-worn military olive-titanium gunmetal base (gritty, grounded, zero plastic!)
    base = np.zeros((h, w, 3), dtype=np.float32)
    base[:, :, 0] = 0.28 + (pat - 0.5) * 0.11 + (br - 0.5) * 0.06
    base[:, :, 1] = 0.30 + (pat - 0.5) * 0.11 + (br - 0.5) * 0.06
    base[:, :, 2] = 0.31 + (pat - 0.5) * 0.10 + (br - 0.5) * 0.06

    # Desaturated battle-worn oxblood-crimson squad band & faded khaki-ochre stencil stripe
    oxblood_band = ((v > 0.27) & (v < 0.42)).astype(np.float32)
    khaki_band = ((v > 0.445) & (v < 0.482)).astype(np.float32)
    paint_chip = np.clip((pat - 0.44) * 3.1 + scratches * 1.15 + edge_wear * 1.05, 0.0, 1.0)
    oxblood_m = oxblood_band * (1.0 - paint_chip * 0.82)
    khaki_m = khaki_band * (1.0 - paint_chip * 0.85)

    # Muted military oxblood & weathered khaki (NO toy fire-engine red or canary yellow!)
    oxblood_col = np.array([0.36, 0.12, 0.10], dtype=np.float32)
    khaki_col = np.array([0.48, 0.39, 0.22], dtype=np.float32)
    albedo = base * (1.0 - oxblood_m[:, :, None]) + oxblood_col[None, None, :] * oxblood_m[:, :, None]
    albedo = albedo * (1.0 - khaki_m[:, :, None]) + khaki_col[None, None, :] * khaki_m[:, :, None]

    # Bare bright brushed durasteel exposed along chipped bevels & combat scrapes
    bare_steel_m = np.clip(edge_wear * 0.96 + scratches * 0.88, 0.0, 1.0)
    bare_steel_col = np.stack([
        0.58 + (br - 0.5) * 0.14,
        0.60 + (br - 0.5) * 0.14,
        0.63 + (br - 0.5) * 0.14,
    ], axis=-1)
    albedo = albedo * (1.0 - bare_steel_m[:, :, None]) + bare_steel_col * bare_steel_m[:, :, None]

    # Carbon thruster soot streaks, coastal grime & oil staining in seams/crevices
    soot_m = np.clip((1.0 - ao) * 0.92 + np.clip(soot_n - 0.56, 0.0, 1.0) * 0.72, 0.0, 0.65)
    grime_col = np.array([0.11, 0.11, 0.10], dtype=np.float32)
    albedo = albedo * (1.0 - soot_m[:, :, None]) + grime_col[None, None, :] * soot_m[:, :, None]
    albedo = np.clip(albedo * (0.72 + 0.28 * ao[:, :, None]), 0.05, 0.76)

    metallic = np.clip(0.36 + bare_steel_m * 0.54 - soot_m * 0.24, 0.08, 0.92)
    roughness = np.clip(0.48 + (fine - 0.5) * 0.16 - bare_steel_m * 0.24 + soot_m * 0.30, 0.20, 0.88)

    normal = height_to_normal(height, strength=3.8)
    orm = np.stack([np.clip(ao, 0.22, 1.0), roughness, metallic], axis=-1)
    return albedo, normal, orm


def build_chassis_metal_textures(size: int = 1024) -> tuple[np.ndarray, np.ndarray, np.ndarray]:
    """Forged dark gunmetal-iron turbine housings, shrouded laser cannon barrels, frame & skids."""
    h = w = size
    yy, _ = np.mgrid[0:h, 0:w].astype(np.float32)
    v = yy / h

    pat = fbm(h, w, seed=7201, octaves=5)
    br = brushed_noise(h, w, seed=7202, horiz=True)
    scratches = _add_scratches(h, w, seed=7203, count=240)

    ribs = 0.5 + 0.5 * np.sin(v * math.tau * 36.0)
    band = ((v > 0.12) & (v < 0.88)).astype(np.float32)
    height = np.clip(0.52 + ribs * 0.13 * band + (br - 0.5) * 0.10 + (pat - 0.5) * 0.08 - scratches * 0.09, 0.0, 1.0)
    ao = np.clip(0.80 + ribs * 0.20 - np.clip(pat - 0.56, 0.0, 1.0) * 0.36, 0.32, 1.0)

    soot_m = np.clip((v - 0.72) / 0.24, 0.0, 1.0)
    albedo = np.zeros((h, w, 3), dtype=np.float32)
    albedo[:, :, 0] = 0.25 + (br - 0.5) * 0.11 + scratches * 0.25 - soot_m * 0.06
    albedo[:, :, 1] = 0.26 + (br - 0.5) * 0.11 + scratches * 0.25 - soot_m * 0.07
    albedo[:, :, 2] = 0.28 + (br - 0.5) * 0.11 + scratches * 0.26 - soot_m * 0.08
    albedo = np.clip(albedo * (0.70 + 0.30 * ao[:, :, None]), 0.05, 0.74)

    metallic = np.clip(0.84 + scratches * 0.09 - (1.0 - ao) * 0.22, 0.54, 0.94)
    roughness = np.clip(0.35 + (pat - 0.5) * 0.17 - scratches * 0.12 + (1.0 - ao) * 0.26, 0.18, 0.76)

    normal = height_to_normal(height, strength=3.4)
    orm = np.stack([ao, roughness, metallic], axis=-1)
    return albedo, normal, orm


def build_copper_coil_textures(size: int = 512) -> tuple[np.ndarray, np.ndarray, np.ndarray]:
    """Burnished weathered bronze/copper heat-exchanger radiator fins & hydraulic couplings."""
    h = w = size
    yy, _ = np.mgrid[0:h, 0:w].astype(np.float32)
    v = yy / h
    pat = fbm(h, w, seed=7301, octaves=4)
    br = brushed_noise(h, w, seed=7302, horiz=True)

    fins = 0.5 + 0.5 * np.sin(v * math.tau * 28.0)
    height = np.clip(0.46 + fins * 0.34 + (br - 0.5) * 0.06, 0.0, 1.0)
    ao = np.clip(0.60 + fins * 0.40, 0.34, 1.0)
    oxide = np.clip((1.0 - fins) * 0.62 + np.clip(pat - 0.54, 0.0, 1.0) * 0.78, 0.0, 0.74)

    albedo = np.zeros((h, w, 3), dtype=np.float32)
    albedo[:, :, 0] = 0.66 * (1.0 - oxide * 0.52) + 0.16 * oxide + (br - 0.5) * 0.07
    albedo[:, :, 1] = 0.42 * (1.0 - oxide * 0.42) + 0.19 * oxide + (br - 0.5) * 0.05
    albedo[:, :, 2] = 0.22 * (1.0 - oxide * 0.34) + 0.14 * oxide + (br - 0.5) * 0.04
    albedo = np.clip(albedo * (0.76 + 0.24 * ao[:, :, None]), 0.06, 0.78)

    metallic = np.clip(0.86 - oxide * 0.46, 0.32, 0.94)
    roughness = np.clip(0.28 + oxide * 0.40 + (pat - 0.5) * 0.12, 0.18, 0.80)
    normal = height_to_normal(height, strength=3.6)
    orm = np.stack([ao, roughness, metallic], axis=-1)
    return albedo, normal, orm


def build_leather_textures(size: int = 512) -> tuple[np.ndarray, np.ndarray, np.ndarray]:
    """Weathered quilted espresso-sienna synthetic rider saddle & grip leather."""
    h = w = size
    yy, _ = np.mgrid[0:h, 0:w].astype(np.float32)
    v = yy / h
    grain = fbm(h, w, seed=7401, octaves=5)
    fine = fbm(h, w, seed=7402, octaves=4)

    rib_wave = np.abs(np.sin(v * math.pi * 9.0))
    rib_h = np.power(rib_wave, 0.35)
    height = np.clip(0.35 + rib_h * 0.42 + (grain - 0.5) * 0.14 + (fine - 0.5) * 0.08, 0.0, 1.0)
    ao = np.clip(0.58 + rib_h * 0.42, 0.38, 1.0)
    wear = np.clip((rib_h - 0.62) * 1.9 + (grain - 0.45) * 0.7, 0.0, 1.0)

    albedo = np.zeros((h, w, 3), dtype=np.float32)
    albedo[:, :, 0] = 0.22 + wear * 0.11 + (grain - 0.5) * 0.04
    albedo[:, :, 1] = 0.15 + wear * 0.07 + (grain - 0.5) * 0.03
    albedo[:, :, 2] = 0.11 + wear * 0.05 + (grain - 0.5) * 0.03
    albedo = np.clip(albedo * (0.74 + 0.26 * ao[:, :, None]), 0.05, 0.44)

    metallic = np.zeros((h, w), dtype=np.float32)
    roughness = np.clip(0.74 - wear * 0.18 + (fine - 0.5) * 0.10, 0.46, 0.90)
    normal = height_to_normal(height, strength=3.0)
    orm = np.stack([ao, roughness, metallic], axis=-1)
    return albedo, normal, orm


def build_translucent_glass_textures(size: int = 512) -> tuple[np.ndarray, np.ndarray, np.ndarray]:
    """True translucent smoked ballistic windscreen glass (`RGBA` for glTF `alphaMode: BLEND`)!
    Clear smoked tint (`alpha ~0.32..0.46` across viewing pane, crisp dark rubber gasket seal along
    outer perimeter) so the backlit Aurebesh cockpit telemetry console & handlebars show right through!"""
    h = w = size
    yy, xx = np.mgrid[0:h, 0:w].astype(np.float32)
    u = xx / w
    v = yy / h
    pat = fbm(h, w, seed=7501, octaves=3)
    scratches = _add_scratches(h, w, seed=7502, count=42)

    edge = np.maximum(np.abs(u - 0.5) * 2.0, np.abs(v - 0.5) * 2.0)
    rim = np.clip((edge - 0.86) / 0.14, 0.0, 1.0)

    rgba = np.zeros((h, w, 4), dtype=np.float32)
    # Cool smoked cyan-slate ballistic tint
    rgba[:, :, 0] = np.clip(0.14 + rim * 0.06 + scratches * 0.10 + (pat - 0.5) * 0.02, 0.04, 0.45)
    rgba[:, :, 1] = np.clip(0.24 + rim * 0.06 + scratches * 0.12 + (pat - 0.5) * 0.02, 0.06, 0.52)
    rgba[:, :, 2] = np.clip(0.30 + rim * 0.06 + scratches * 0.12 + (pat - 0.5) * 0.02, 0.08, 0.58)
    # Translucent center (`0.38` alpha) rising smoothly to sealed dark perimeter rim (`0.78`)
    rgba[:, :, 3] = np.clip(0.36 + scratches * 0.14 + rim * 0.42, 0.28, 0.84)

    height = np.clip(0.5 + rim * 0.14 - scratches * 0.06, 0.0, 1.0)
    normal = height_to_normal(height, strength=1.1)
    ao = np.clip(1.0 - rim * 0.20, 0.78, 1.0)
    roughness = np.clip(0.09 + scratches * 0.14 + rim * 0.26, 0.08, 0.42)
    metallic = np.clip(0.05 + rim * 0.18, 0.04, 0.28)
    orm = np.stack([ao, roughness, metallic], axis=-1)
    return rgba, normal, orm


def build_console_textures(size: int = 512) -> tuple[np.ndarray, np.ndarray, np.ndarray, np.ndarray]:
    """Bright, legible backlit canon Aurebesh cockpit tactical console visible through smoked glass."""
    h = w = size
    yy, xx = np.mgrid[0:h, 0:w].astype(np.float32)
    u = xx / w
    v = yy / h

    pat = fbm(h, w, seed=7601, octaves=3)
    albedo = np.full((h, w, 3), 0.10, dtype=np.float32)
    albedo += (pat[:, :, None] - 0.5) * 0.03
    emissive = np.zeros((h, w, 3), dtype=np.float32)

    screen = (u > 0.07) & (u < 0.93) & (v > 0.08) & (v < 0.92)
    albedo[screen] = np.array([0.04, 0.14, 0.16], dtype=np.float32)
    emissive[screen] = np.array([0.03, 0.14, 0.16], dtype=np.float32)

    t1 = render_aurebesh_text(h, w, "SWP RAID", 0.12, 0.88, 0.58, 0.82, stroke=0.010)
    t2 = render_aurebesh_text(h, w, "ARMED", 0.16, 0.84, 0.28, 0.48, stroke=0.010)
    bar_bg = (u > 0.14) & (u < 0.86) & (v > 0.12) & (v < 0.22)
    bar_fill = (u > 0.15) & (u < 0.72) & (v > 0.13) & (v < 0.21)

    cyan = np.array([0.22, 0.80, 0.84], dtype=np.float32)
    amber = np.array([0.84, 0.50, 0.14], dtype=np.float32)
    emissive += t1[:, :, None] * cyan[None, None, :]
    emissive += t2[:, :, None] * amber[None, None, :]
    emissive[bar_bg] += np.array([0.06, 0.18, 0.20], dtype=np.float32)
    emissive[bar_fill] += np.array([0.78, 0.30, 0.12], dtype=np.float32)

    emissive = np.clip(emissive, 0.0, 0.82)
    albedo = np.clip(albedo + emissive * 0.55, 0.02, 0.82)
    height = np.where(screen, 0.35, 0.72).astype(np.float32)
    normal = height_to_normal(height, strength=2.0)
    ao = np.where(screen, 0.90, 0.96).astype(np.float32)
    roughness = np.where(screen, 0.18, 0.50).astype(np.float32)
    metallic = np.where(screen, 0.08, 0.55).astype(np.float32)
    orm = np.stack([ao, roughness, metallic], axis=-1)
    return albedo, normal, orm, emissive


def build_emissive_core_textures(
    color: tuple[float, float, float],
    seed: int,
    size: int = 256,
) -> tuple[np.ndarray, np.ndarray, np.ndarray]:
    """Bloom-safe textured plasma/lamp emissive core (radial plasma gradient, zero flat swatch)."""
    h = w = size
    yy, xx = np.mgrid[0:h, 0:w].astype(np.float32)
    u = xx / w - 0.5
    v = yy / h - 0.5
    rad = np.sqrt(u * u + v * v) * 2.0
    n = fbm(h, w, seed=seed, octaves=3)
    glow = np.clip(1.05 - rad * 0.48 + (n - 0.5) * 0.18, 0.28, 1.0)
    c = np.array(color, dtype=np.float32)
    albedo = np.clip(c[None, None, :] * glow[:, :, None], 0.05, 0.82)
    emissive = np.clip(c[None, None, :] * glow[:, :, None] * 0.96, 0.05, 0.82)
    orm = np.stack([
        np.ones((h, w), dtype=np.float32),
        np.full((h, w), 0.24, dtype=np.float32),
        np.full((h, w), 0.15, dtype=np.float32),
    ], axis=-1)
    return albedo, orm, emissive


# ---------------------------------------------------------------------------
# Sculpted Loft, Airfoil Fin, Hollow Exhaust Pod & Translucent Canopy Builders
# ---------------------------------------------------------------------------

def _merge_sub(dst: bmesh.types.BMesh, src: bmesh.types.BMesh) -> None:
    tmp = bpy.data.meshes.new("_tmp_swoop_sub")
    src.to_mesh(tmp)
    src.free()
    dst.from_mesh(tmp)
    bpy.data.meshes.remove(tmp)


def add_lofted_fuselage(
    bm: bmesh.types.BMesh,
    stations: list[tuple[float, list[tuple[float, float]]]],
    uv_scale: float = 0.55,
) -> None:
    """Lofts a closed, watertight sculpted Star Wars chined fuselage or contoured straddle saddle along Y."""
    sub = bmesh.new()
    n_ring = len(stations[0][1])
    rings: list[list[bmesh.types.BMVert]] = []
    for y, pts in stations:
        assert len(pts) == n_ring
        rings.append([sub.verts.new(Vector((x, y, z))) for x, z in pts])

    for k in range(len(rings) - 1):
        r0, r1 = rings[k], rings[k + 1]
        for i in range(n_ring):
            ni = (i + 1) % n_ring
            sub.faces.new([r0[i], r0[ni], r1[ni], r1[i]])

    for end_idx, reverse in ((0, True), (-1, False)):
        ring = rings[end_idx]
        y_end = stations[end_idx][0]
        cx = sum(v.co.x for v in ring) / n_ring
        cz = sum(v.co.z for v in ring) / n_ring
        vc = sub.verts.new(Vector((cx, y_end, cz)))
        for i in range(n_ring):
            ni = (i + 1) % n_ring
            if reverse:
                sub.faces.new([ring[ni], ring[i], vc])
            else:
                sub.faces.new([ring[i], ring[ni], vc])

    bmesh.ops.recalc_face_normals(sub, faces=sub.faces)
    auto_box_uv(sub, scale=uv_scale)
    ensure_positive_uvs(sub)
    _merge_sub(bm, sub)


def add_hollow_exhaust_pod(
    bm_metal: bmesh.types.BMesh,
    bm_glow: bmesh.types.BMesh,
    center_xz: tuple[float, float],
    y_rear: float,
    body_len: float,
    r_body: float,
    r_rim: float,
    recess_depth: float,
    segs: int = 24,
) -> None:
    """Sculpts a closed manifold turbine pod oriented along +Y (exhaust opening facing +Y)
    with a genuinely hollow recessed convergent-divergent nozzle and glowing inner plasma core."""
    cx, cz = center_xz
    r_in_floor = r_rim * 0.56
    r_in_lip = r_rim * 0.84
    z_rear = 0.0
    z_in = -recess_depth
    z_front = -body_len
    profile = [
        (r_in_floor, z_in),
        (r_in_lip, z_rear - 0.015),
        (r_rim, z_rear),
        (r_rim * 1.07, z_rear - 0.08),
        (r_rim * 0.90, z_rear - 0.22),
        (r_body, z_rear - 0.34),
        (r_body * 1.03, z_front + 0.32),
        (r_body * 0.92, z_front + 0.10),
        (r_body * 0.68, z_front),
    ]
    add_lathe(
        bm_metal,
        profile,
        segs=segs,
        center=(cx, y_rear, cz),
        rot_xyz=(-math.pi * 0.5, 0.0, 0.0),
        cap_bottom=True,
        cap_top=True,
    )
    add_cylinder(
        bm_glow,
        center=(cx, y_rear - recess_depth + 0.04, cz),
        r1=r_in_floor * 0.92,
        r2=r_in_floor * 0.72,
        depth=0.06,
        segs=segs,
        rot_xyz=(-math.pi * 0.5, 0.0, 0.0),
    )


def add_curved_windscreen_single_pane(
    bm_glass: bmesh.types.BMesh,
    bm_frame: bmesh.types.BMesh,
    y_back: float,
    y_front: float,
    z_bot: float,
    z_top: float,
    half_w_back: float,
    half_w_front: float,
    segs_u: int = 14,
    segs_v: int = 7,
) -> None:
    """Builds a clean translucent single-sheet curved smoked ballistic windscreen (`double_sided=True`,
    explicit UV `[0..1]` for edge gasket framing) wrapped in a solid beveled dark gunmetal canopy
    arch frame so the backlit Aurebesh cockpit console reads crisply right through the glass!"""
    sub = bmesh.new()
    uv_layer = sub.loops.layers.uv.verify()
    grid: list[list[bmesh.types.BMVert]] = []
    rim_top: list[tuple[float, float, float]] = []
    rim_left: list[tuple[float, float, float]] = []
    rim_right: list[tuple[float, float, float]] = []

    for iv in range(segs_v + 1):
        tv = iv / segs_v  # 0 = rear/top crest (+Y), 1 = forward/nose base (-Y)
        y = y_back + (y_front - y_back) * tv
        z_center = z_top - (z_top - z_bot) * (tv ** 1.32)
        hw = half_w_back + (half_w_front - half_w_back) * tv
        arch_drop = 0.095 * (1.0 - tv * 0.42)
        row = []
        for iu in range(segs_u + 1):
            tu = iu / segs_u
            s = tu * 2.0 - 1.0
            x = s * hw
            z = z_center - arch_drop * (s * s)
            row.append(sub.verts.new(Vector((x, y, z))))
            if iv == 0:
                rim_top.append((x, y, z))
            if iu == 0:
                rim_left.append((x, y, z))
            if iu == segs_u:
                rim_right.append((x, y, z))
        grid.append(row)

    for iv in range(segs_v):
        v0, v1 = iv / segs_v, (iv + 1) / segs_v
        for iu in range(segs_u):
            u0, u1 = iu / segs_u, (iu + 1) / segs_u
            f = sub.faces.new([grid[iv][iu], grid[iv + 1][iu], grid[iv + 1][iu + 1], grid[iv][iu + 1]])
            for lp, uv in zip(f.loops, [(u0, v0), (u0, v1), (u1, v1), (u1, v0)]):
                lp[uv_layer].uv = uv

    # Ensure outward +Z/-Y normals and strictly positive UVs
    bmesh.ops.recalc_face_normals(sub, faces=sub.faces)
    ensure_positive_uvs(sub)
    _merge_sub(bm_glass, sub)

    # Solid dark gunmetal canopy perimeter arch frame & twin side bow rails
    add_swept_polyline(bm_frame, rim_top, wx=0.024, wy=0.026, uv_scale=1.2)
    add_swept_polyline(bm_frame, rim_left, wx=0.024, wy=0.024, uv_scale=1.2)
    add_swept_polyline(bm_frame, rim_right, wx=0.024, wy=0.024, uv_scale=1.2)
    # Central sleek reinforced canopy divider rib
    mid_spine = [
        (0.0, y_back + (y_front - y_back) * (iv / segs_v), z_top - (z_top - z_bot) * ((iv / segs_v) ** 1.32) + 0.008)
        for iv in range(segs_v + 1)
    ]
    add_swept_polyline(bm_frame, mid_spine, wx=0.016, wy=0.016, uv_scale=1.2)


def add_sculpted_airfoil_fin(
    bm_armor: bmesh.types.BMesh,
    bm_metal: bmesh.types.BMesh,
    side: float,
    root_y0: float,
    root_y1: float,
    tip_y0: float,
    tip_y1: float,
    root_x: float,
    root_z: float,
    tip_x: float,
    tip_z: float,
    thick_root: float = 0.068,
    thick_tip: float = 0.024,
) -> None:
    """Adds a thick, multi-faceted tapered diamond-airfoil stabilizer fin / forward vane with
    chamfered leading/trailing edges, gunmetal root mounting collar, structural stiffener ribs,
    and armored tip bumper (ZERO flat paper-thin slabs!)."""
    sub = bmesh.new()
    v_span = Vector((side * (tip_x - root_x), 0.0, tip_z - root_z))
    n_unit = Vector((v_span.z, 0.0, -v_span.x)).normalized()
    if side < 0:
        n_unit = -n_unit

    def airfoil_ring(cx: float, y0: float, y1: float, cz: float, half_t: float) -> list[bmesh.types.BMVert]:
        ym1 = y0 + (y1 - y0) * 0.28
        ym2 = y0 + (y1 - y0) * 0.72
        return [
            sub.verts.new(Vector((cx, y0, cz))),                              # sharp beveled leading edge
            sub.verts.new(Vector((cx, ym1, cz)) + n_unit * half_t),           # upper front chine
            sub.verts.new(Vector((cx, ym2, cz)) + n_unit * (half_t * 0.78)),  # upper aft chine
            sub.verts.new(Vector((cx, y1, cz))),                              # sharp trailing edge
            sub.verts.new(Vector((cx, ym2, cz)) - n_unit * (half_t * 0.78)),  # lower aft chine
            sub.verts.new(Vector((cx, ym1, cz)) - n_unit * half_t),           # lower front chine
        ]

    # 3 spanwise stations (root -> mid-rib -> beveled wingtip)
    s0 = airfoil_ring(side * root_x, root_y0, root_y1, root_z, thick_root * 0.5)
    mid_x = side * (root_x + (tip_x - root_x) * 0.52)
    mid_z = root_z + (tip_z - root_z) * 0.52
    mid_y0 = root_y0 + (tip_y0 - root_y0) * 0.52
    mid_y1 = root_y1 + (tip_y1 - root_y1) * 0.52
    s1 = airfoil_ring(mid_x, mid_y0, mid_y1, mid_z, (thick_root * 0.45 + thick_tip * 0.55) * 0.5)
    s2 = airfoil_ring(side * tip_x, tip_y0, tip_y1, tip_z, thick_tip * 0.5)

    n = len(s0)
    for r0, r1 in ((s0, s1), (s1, s2)):
        for i in range(n):
            ni = (i + 1) % n
            sub.faces.new([r0[i], r0[ni], r1[ni], r1[i]])

    # End caps at root & tip
    for ring, rev in ((s0, True), (s2, False)):
        c = sum((v.co for v in ring), Vector((0, 0, 0))) / n
        vc = sub.verts.new(c)
        for i in range(n):
            ni = (i + 1) % n
            sub.faces.new([ring[ni], ring[i], vc] if rev else [ring[i], ring[ni], vc])

    bmesh.ops.recalc_face_normals(sub, faces=sub.faces)
    auto_box_uv(sub, scale=0.82)
    ensure_positive_uvs(sub)
    _merge_sub(bm_armor, sub)

    # Raised structural gunmetal stiffener spar & armored root-to-tip leading-edge rib + tip bumper
    add_tube_between(
        bm_metal,
        (side * root_x, root_y0 + (root_y1 - root_y0) * 0.30, root_z),
        (side * tip_x, tip_y0 + (tip_y1 - tip_y0) * 0.30, tip_z),
        radius=0.022,
        segs=10,
        r1=0.013,
    )
    # Armored wingtip rail / sensor bumper
    add_tube_between(
        bm_metal,
        (side * tip_x, tip_y0 - 0.02, tip_z),
        (side * tip_x, tip_y1 + 0.02, tip_z),
        radius=0.017,
        segs=10,
    )
    # Root structural mounting clamp block
    add_beveled_box(
        bm_metal,
        (side * root_x, (root_y0 + root_y1) * 0.5, root_z),
        (0.085, abs(root_y1 - root_y0) * 0.72, 0.075),
        bevel=0.008,
    )


def make_clean_obj(
    name: str,
    bm: bmesh.types.BMesh,
    mat: bpy.types.Material,
    smooth: bool = False,
) -> bpy.types.Object:
    if len(bm.faces) > 2:
        bmesh.ops.recalc_face_normals(bm, faces=bm.faces)
    bmesh.ops.triangulate(bm, faces=bm.faces)
    ensure_positive_uvs(bm)
    mesh = bpy.data.meshes.new(name)
    bm.to_mesh(mesh)
    bm.free()
    if smooth:
        mesh.polygons.foreach_set("use_smooth", [True] * len(mesh.polygons))
    mesh.materials.append(mat)
    obj = bpy.data.objects.new(name, mesh)
    bpy.context.scene.collection.objects.link(obj)
    return obj


# ---------------------------------------------------------------------------
# Hero Swoop Bike Assembly (`pr_tel_surf_swoop.glb`, Canonical Odyssey -Y Front)
# ---------------------------------------------------------------------------

def build_telos_surface_swoop(out_path: Path) -> None:
    clear_scene()
    with tempfile.TemporaryDirectory(prefix="pr_tel_swoop_tex_") as tmp_s:
        tmp_dir = Path(tmp_s)

        # 1. Synthesize all weathered PBR materials
        arm_alb, arm_nrm, arm_orm = build_armor_textures(1024)
        mat_armor = make_pbr_mat("swoop_hull_armor", tmp_dir, arm_alb, arm_nrm, arm_orm)

        met_alb, met_nrm, met_orm = build_chassis_metal_textures(1024)
        mat_metal = make_pbr_mat("swoop_chassis_metal", tmp_dir, met_alb, met_nrm, met_orm)

        cop_alb, cop_nrm, cop_orm = build_copper_coil_textures(512)
        mat_copper = make_pbr_mat("swoop_copper_coil", tmp_dir, cop_alb, cop_nrm, cop_orm)

        lth_alb, lth_nrm, lth_orm = build_leather_textures(512)
        mat_leather = make_pbr_mat("swoop_saddle_leather", tmp_dir, lth_alb, lth_nrm, lth_orm)

        # True translucent smoked canopy glass (`alphaMode: BLEND`, `double_sided: True`)!
        gls_rgba, gls_nrm, gls_orm = build_translucent_glass_textures(512)
        mat_glass = make_pbr_mat(
            "swoop_windscreen_glass",
            tmp_dir,
            gls_rgba,
            gls_nrm,
            gls_orm,
            alpha_mode="BLEND",
            double_sided=True,
        )

        con_alb, con_nrm, con_orm, con_em = build_console_textures(512)
        mat_console = make_pbr_mat(
            "swoop_cockpit_console", tmp_dir, con_alb, con_nrm, con_orm,
            emissive=con_em, emissive_strength=1.75,
        )

        cy_alb, cy_orm, cy_em = build_emissive_core_textures((0.26, 0.78, 0.84), seed=7701)
        mat_em_cyan = make_pbr_mat(
            "swoop_thruster_cyan", tmp_dir, cy_alb, orm=cy_orm,
            emissive=cy_em, emissive_strength=1.65,
        )

        am_alb, am_orm, am_em = build_emissive_core_textures((0.84, 0.62, 0.20), seed=7702)
        mat_em_amber = make_pbr_mat(
            "swoop_headlamp_amber", tmp_dir, am_alb, orm=am_orm,
            emissive=am_em, emissive_strength=1.55,
        )

        rd_alb, rd_orm, rd_em = build_emissive_core_textures((0.76, 0.14, 0.10), seed=7703)
        mat_em_red = make_pbr_mat(
            "swoop_cannon_red", tmp_dir, rd_alb, orm=rd_orm,
            emissive=rd_em, emissive_strength=1.45,
        )

        bm_armor = bmesh.new()
        bm_metal_flat = bmesh.new()
        bm_metal_smooth = bmesh.new()
        bm_copper = bmesh.new()
        bm_leather = bmesh.new()
        bm_glass = bmesh.new()
        bm_console = bmesh.new()
        bm_em_cyan = bmesh.new()
        bm_em_amber = bmesh.new()
        bm_em_red = bmesh.new()

        # ==================================================================
        # A. SCULPTED LOFTED CENTRAL ARMORED HULL WITH CONCAVE KNEE-CUTOUT WAIST
        #    Y = -1.62 (predator nose) -> +1.66 (rear thruster shroud)
        #    Slimmed cleanly at Y = 0.00..+0.62 (`w_mid = 0.18..0.20`, open side clearance
        #    so a 1.75 m heavily armored mercenary straddles cleanly with ZERO thigh clipping!)
        # ==================================================================
        def chine_ring(
            w_top: float, w_mid: float, w_bot: float,
            z_bot: float, z_mid_lo: float, z_mid_hi: float, z_top: float,
        ) -> list[tuple[float, float]]:
            return [
                (-w_bot, z_bot),
                (w_bot, z_bot),
                (w_mid, z_mid_lo),
                (w_mid, z_mid_hi),
                (w_top, z_top),
                (-w_top, z_top),
                (-w_mid, z_mid_hi),
                (-w_mid, z_mid_lo),
            ]

        hull_stations = [
            (-1.62, chine_ring(0.08, 0.14, 0.09, 0.34, 0.42, 0.52, 0.56)),  # sharp forward prow tip (-Y)
            (-1.16, chine_ring(0.18, 0.31, 0.18, 0.28, 0.42, 0.62, 0.70)),  # tapered predator nose
            (-0.70, chine_ring(0.25, 0.39, 0.24, 0.24, 0.40, 0.72, 0.85)),  # broad armored nose shoulders
            (-0.26, chine_ring(0.21, 0.30, 0.20, 0.22, 0.38, 0.70, 0.84)),  # cockpit cowling / tank crest
            (0.02,  chine_ring(0.15, 0.19, 0.16, 0.22, 0.34, 0.52, 0.58)),  # concave knee-cutout waist!
            (0.34,  chine_ring(0.15, 0.18, 0.15, 0.22, 0.33, 0.48, 0.53)),  # open straddle saddle spine!
            (0.66,  chine_ring(0.18, 0.25, 0.18, 0.22, 0.36, 0.58, 0.68)),  # smooth rise behind saddle
            (1.14,  chine_ring(0.25, 0.37, 0.24, 0.24, 0.40, 0.70, 0.82)),  # muscular rear engine deck
            (1.66,  chine_ring(0.17, 0.26, 0.19, 0.32, 0.44, 0.64, 0.74)),  # rear main thruster shroud (+Y)
        ]
        add_lofted_fuselage(bm_armor, hull_stations, uv_scale=0.52)

        # Layered bolt-on sloped glacis armor plates & central ridge
        add_tapered_box(
            bm_armor,
            center=(0.0, -0.94, 0.81),
            bot_xy=(0.44, 0.70),
            top_xy=(0.30, 0.54),
            height=0.072,
            rot_xyz=(0.20, 0.0, 0.0),
        )
        add_beveled_box(bm_armor, (0.0, -1.36, 0.64), (0.20, 0.44, 0.058), bevel=0.012, rot_xyz=(0.26, 0.0, 0.0))

        # Forward angled cheek fairings & rear thruster cowlings (strictly clear of rider thigh zone Y=0..0.66!)
        for side in (-1.0, 1.0):
            add_tapered_box(
                bm_armor,
                center=(side * 0.40, -0.64, 0.58),
                bot_xy=(0.15, 0.74),
                top_xy=(0.10, 0.58),
                height=0.25,
                rot_xyz=(0.0, side * 0.18, -side * 0.08),
            )
            add_beveled_box(
                bm_armor,
                (side * 0.37, 1.12, 0.64),
                (0.18, 0.64, 0.26),
                bevel=0.018,
                rot_xyz=(0.0, side * -0.14, side * 0.06),
            )
            add_louver_vent(
                bm_metal_flat,
                bm_copper,
                center=(side * 0.46, -0.64, 0.56),
                width=0.38,
                height=0.14,
                depth=0.032,
                n_slats=5,
                rot_xyz=(0.0, 0.0, -side * math.pi * 0.5),
            )

        # ==================================================================
        # B. TWIN SWEPT FORWARD STEERING FORK BOOMS & SCULPTED RIBBED AIRFOIL FINS
        # ==================================================================
        for side in (-1.0, 1.0):
            boom_pts = [
                (side * 0.30, -0.78, 0.58),
                (side * 0.41, -1.26, 0.58),
                (side * 0.47, -1.78, 0.57),
                (side * 0.43, -2.30, 0.58),
            ]
            add_swept_polyline(bm_armor, boom_pts, wx=0.082, wy=0.098, uv_scale=0.62)
            add_tube_between(bm_metal_smooth, (side * 0.22, -0.92, 0.34), (side * 0.44, -1.86, 0.46), radius=0.028, segs=12)
            add_tube_between(bm_metal_smooth, (side * 0.39, -1.34, 0.56), (side * 0.45, -1.42, 0.44), radius=0.022, segs=10)
            # Thick beveled ribbed forward air-brake steering vane airfoil (`-Y`)
            add_sculpted_airfoil_fin(
                bm_armor,
                bm_metal_flat,
                side=side,
                root_y0=-2.34, root_y1=-1.72,
                tip_y0=-2.44, tip_y1=-1.88,
                root_x=0.45, root_z=0.58,
                tip_x=0.79, tip_z=0.68,
                thick_root=0.064,
                thick_tip=0.024,
            )
            # Thick beveled ribbed dorsal V-tail stabilizer fin (`+Y`)
            add_sculpted_airfoil_fin(
                bm_armor,
                bm_metal_flat,
                side=side,
                root_y0=0.88, root_y1=1.68,
                tip_y0=1.34, tip_y1=2.04,
                root_x=0.27, root_z=0.72,
                tip_x=0.59, tip_z=1.12,
                thick_root=0.072,
                thick_tip=0.026,
            )

        # Forward armored steering stabilizer crossbar & sensor mast
        add_beveled_box(bm_metal_flat, (0.0, -1.72, 0.56), (0.88, 0.090, 0.058), bevel=0.010)
        add_tube_between(bm_metal_smooth, (-0.43, -1.98, 0.54), (0.43, -1.98, 0.54), radius=0.018, segs=10)
        add_cylinder(bm_metal_smooth, (0.0, -1.72, 0.64), 0.036, 0.024, 0.11, segs=16)
        add_tube_between(bm_copper, (0.0, -1.74, 0.66), (0.0, -2.08, 0.66), radius=0.010, segs=8, r1=0.005)

        # ==================================================================
        # C. SHROUDED TWIN REPEATING LASER CANNONS (Muzzles at (±0.46, -2.38, 0.42))
        #    Recessed crimson capacitor glow inside dark gunmetal cage + slotted muzzle brake!
        # ==================================================================
        for side in (-1.0, 1.0):
            cx = side * 0.46
            cz = 0.42
            add_beveled_box(bm_metal_flat, (cx, -1.24, 0.49), (0.098, 0.24, 0.11), bevel=0.010)
            add_beveled_box(bm_metal_flat, (cx, -1.20, cz), (0.132, 0.56, 0.132), bevel=0.014)
            # Armored under-breech capacitor shroud with RECESSED crimson power window + cage bars
            add_beveled_box(bm_armor, (cx, -1.18, cz - 0.088), (0.104, 0.36, 0.072), bevel=0.008)
            add_beveled_box(bm_em_red, (cx + side * 0.044, -1.18, cz - 0.088), (0.012, 0.16, 0.018), bevel=0.002)
            # Protective gunmetal cage ribs straddling the recessed capacitor slot
            for rib_y in (-1.24, -1.18, -1.12):
                add_beveled_box(bm_metal_flat, (cx + side * 0.052, rib_y, cz - 0.088), (0.014, 0.018, 0.064), bevel=0.002)

            # Lathe-turned multi-stepped heavy repeating laser barrel extending along -Y to Y = -2.38
            barrel_profile = [
                (0.058, 0.00),
                (0.058, 0.18),
                (0.045, 0.22),
                (0.045, 0.66),
                (0.037, 0.70),
                (0.037, 0.85),
                (0.052, 0.88),  # heavy slotted muzzle-brake shroud
                (0.052, 0.96),
                (0.032, 0.98),
            ]
            add_lathe(
                bm_metal_smooth,
                barrel_profile,
                segs=20,
                center=(cx, -1.42, cz),
                rot_xyz=(math.pi * 0.5, 0.0, 0.0),
                cap_bottom=True,
                cap_top=True,
            )
            # Slotted dark cooling shroud rails framing the ribbed barrel & muzzle brake!
            for ang_deg in (35, 145, 215, 325):
                a = math.radians(ang_deg)
                rx = cx + math.cos(a) * 0.054
                rz = cz + math.sin(a) * 0.054
                add_tube_between(bm_metal_smooth, (rx, -1.58, rz), (rx, -2.14, rz), radius=0.009, segs=8)
            for fi in range(6):
                fy = -1.62 - fi * 0.072
                add_torus_ring(
                    bm_copper if fi % 2 == 0 else bm_metal_smooth,
                    center=(cx, fy, cz),
                    major_r=0.051,
                    minor_r=0.009,
                    major_segs=20,
                    minor_segs=8,
                    rot_xyz=(math.pi * 0.5, 0.0, 0.0),
                )
            # Subtle deeply recessed crimson emitter core inside muzzle mouth (`Y = -2.37`)
            add_cylinder(
                bm_em_red,
                center=(cx, -2.368, cz),
                r1=0.022, r2=0.018, depth=0.020, segs=16,
                rot_xyz=(math.pi * 0.5, 0.0, 0.0),
            )
            add_tube_between(bm_copper, (side * 0.36, -0.54, 0.44), (cx, -0.96, cz), radius=0.020, segs=10)

        # ==================================================================
        # D. HOLLOW TRI-NOZZLE AFTERBURNER TURBINES (Compact Muscular Rear Pods)
        # ==================================================================
        for side in (-1.0, 1.0):
            nx = side * 0.44
            nz = 0.48
            add_hollow_exhaust_pod(
                bm_metal_smooth,
                bm_em_cyan,
                center_xz=(nx, nz),
                y_rear=1.76,
                body_len=1.08,  # tucked cleanly behind rider calves (Y = +0.68..+1.76)!
                r_body=0.172,
                r_rim=0.148,
                recess_depth=0.28,
                segs=24,
            )
            for cy in (1.42, 1.04, 0.78):
                add_torus_ring(
                    bm_copper,
                    center=(nx, cy, nz),
                    major_r=0.176,
                    minor_r=0.016,
                    major_segs=24,
                    minor_segs=8,
                    rot_xyz=(math.pi * 0.5, 0.0, 0.0),
                )
            add_beveled_box(bm_metal_flat, (side * 0.28, 1.12, 0.46), (0.24, 0.58, 0.14), bevel=0.012)
            add_cylinder(
                bm_copper,
                center=(nx, 0.66, nz),
                r1=0.072, r2=0.016, depth=0.16, segs=16,
                rot_xyz=(math.pi * 0.5, 0.0, 0.0),
            )

        # Oversized Hollow Central Main Afterburner Exhaust Bell (`(0.0, +2.06, 0.54)`)
        add_hollow_exhaust_pod(
            bm_metal_smooth,
            bm_em_cyan,
            center_xz=(0.0, 0.54),
            y_rear=2.06,
            body_len=0.72,
            r_body=0.228,
            r_rim=0.206,
            recess_depth=0.34,
            segs=28,
        )
        add_torus_ring(bm_copper, (0.0, 1.76, 0.54), major_r=0.232, minor_r=0.019, major_segs=28, minor_segs=8, rot_xyz=(math.pi * 0.5, 0.0, 0.0))
        for ai in range(4):
            ang = math.radians(45 + ai * 90)
            px = math.cos(ang) * 0.242
            pz = 0.54 + math.sin(ang) * 0.242
            add_tube_between(bm_metal_smooth, (px * 0.92, 1.50, pz), (px * 0.86, 1.96, pz), radius=0.018, segs=10)

        # Compact tucked copper heat-exchanger coils beneath the slim rider waist (zero leg interference!)
        for side in (-1.0, 1.0):
            add_beveled_box(bm_copper, (side * 0.19, 0.24, 0.34), (0.08, 0.58, 0.12), bevel=0.008)
            add_tube_between(bm_copper, (side * 0.21, -0.44, 0.32), (side * 0.24, 0.72, 0.36), radius=0.020, segs=10)
            add_tube_between(bm_metal_smooth, (side * 0.19, -0.56, 0.26), (side * 0.22, 0.76, 0.28), radius=0.016, segs=10)

        # ==================================================================
        # E. VENTRAL REPULSOR PADS, FORGED SKIDS & PROTRUDING ARMORED FOOTPEGS
        # ==================================================================
        for ry, rr in ((-1.02, 0.20), (0.84, 0.24)):
            add_torus_ring(bm_metal_smooth, (0.0, ry, 0.17), major_r=rr, minor_r=0.032, major_segs=24, minor_segs=10)
            add_cylinder(bm_em_cyan, (0.0, ry, 0.155), rr * 0.78, rr * 0.82, 0.035, segs=22)

        for side in (-1.0, 1.0):
            sx = side * 0.34
            add_beveled_box(bm_metal_flat, (sx, 0.05, 0.028), (0.058, 1.84, 0.056), bevel=0.008)
            add_beveled_box(bm_metal_flat, (sx, -0.96, 0.072), (0.056, 0.24, 0.048), bevel=0.006, rot_xyz=(-0.38, 0.0, 0.0))
            add_tube_between(bm_metal_smooth, (sx, -0.66, 0.04), (side * 0.20, -0.54, 0.26), radius=0.024, segs=10)
            add_tube_between(bm_metal_smooth, (sx, 0.68, 0.04), (side * 0.22, 0.58, 0.26), radius=0.024, segs=10)

            # Prominent protruding armored footpeg stirrup platforms (`X = ±0.46, Y = +0.04, Z = 0.24`)
            # Built specifically for heavy-armored (`a_heavy_01`) mercenary boots!
            add_tube_between(bm_metal_smooth, (side * 0.18, 0.04, 0.25), (side * 0.54, 0.04, 0.24), radius=0.024, segs=12)
            add_tube_between(bm_metal_smooth, (side * 0.20, 0.16, 0.32), (side * 0.48, 0.06, 0.24), radius=0.016, segs=10)
            # Treaded armored boot platform + forward toe-guard plate + rear heel stop
            add_beveled_box(bm_metal_flat, (side * 0.46, 0.04, 0.24), (0.20, 0.14, 0.032), bevel=0.005)
            add_beveled_box(bm_armor, (side * 0.46, -0.04, 0.29), (0.18, 0.028, 0.10), bevel=0.005, rot_xyz=(-0.22, 0.0, 0.0))
            add_beveled_box(bm_metal_flat, (side * 0.46, 0.11, 0.27), (0.16, 0.022, 0.06), bevel=0.004)

        # ==================================================================
        # F. COHESIVE CONTOURED STRADDLE SADDLE, HANDLEBARS, CONSOLE & TRANSLUCENT GLASS
        # ==================================================================
        # Single continuous lofted ergonomic leather straddle saddle sweeping seamlessly
        # from tank knee-bolster (`Y = -0.08`) -> contoured seat pocket (`(0, +0.34, 0.58)`)
        # -> raised supportive lumbar backrest (`Y = +0.80, Z = 0.78`)!
        def saddle_ring(w_top: float, w_bot: float, z_bot: float, z_top: float, crown: float) -> list[tuple[float, float]]:
            return [
                (-w_bot, z_bot),
                (w_bot, z_bot),
                (w_top, z_top),
                (w_top * 0.45, z_top + crown),
                (-w_top * 0.45, z_top + crown),
                (-w_top, z_top),
            ]

        saddle_stations = [
            (-0.10, saddle_ring(0.14, 0.16, 0.56, 0.65, 0.025)),  # forward tank bolster lip
            (0.06,  saddle_ring(0.16, 0.19, 0.52, 0.59, 0.020)),  # narrow inner-thigh pommel
            (0.24,  saddle_ring(0.21, 0.23, 0.49, 0.57, 0.015)),  # wide sculpted rider seat pocket
            (0.42,  saddle_ring(0.22, 0.24, 0.50, 0.58, 0.018)),  # seat rear dish (`anchor=(0,+0.34,0.58)`)
            (0.60,  saddle_ring(0.20, 0.23, 0.55, 0.67, 0.024)),  # curved lumbar rise
            (0.78,  saddle_ring(0.16, 0.20, 0.64, 0.77, 0.028)),  # sculpted backrest crest
        ]
        add_lofted_fuselage(bm_leather, saddle_stations, uv_scale=1.15)
        # Gunmetal structural saddle cradle rails flanking seat underside
        for side in (-1.0, 1.0):
            add_tube_between(bm_metal_smooth, (side * 0.19, 0.02, 0.50), (side * 0.21, 0.72, 0.62), radius=0.018, segs=10)
            # Contoured rubber/leather knee-grip pads recessed into tank cutouts
            add_beveled_box(bm_leather, (side * 0.22, -0.14, 0.56), (0.042, 0.30, 0.14), bevel=0.010, rot_xyz=(0.0, side * 0.16, side * -0.14))

        # Bright backlit Aurebesh cockpit tactical console angled cleanly toward rider & visible through glass!
        add_beveled_box(bm_metal_flat, (0.0, -0.34, 0.86), (0.36, 0.24, 0.11), bevel=0.014, rot_xyz=(0.52, 0.0, 0.0))
        add_quad_panel(bm_console, (0.0, -0.26, 0.915), width=0.28, height=0.15, rot_xyz=(0.52, 0.0, math.pi))

        # Twin steering column risers, angled handlebars (`grips at (±0.34, -0.15, 0.98)`), levers
        for side in (-1.0, 1.0):
            add_tube_between(bm_metal_smooth, (side * 0.12, -0.34, 0.78), (side * 0.18, -0.26, 0.97), radius=0.022, segs=12)
            add_tube_between(bm_metal_smooth, (side * 0.18, -0.26, 0.97), (side * 0.38, -0.13, 0.98), radius=0.019, segs=12)
            add_tube_between(bm_leather, (side * 0.24, -0.22, 0.975), (side * 0.40, -0.115, 0.982), radius=0.025, segs=12)
            add_tube_between(bm_copper, (side * 0.25, -0.25, 0.975), (side * 0.37, -0.19, 0.978), radius=0.008, segs=8)

        # TRUE TRANSLUCENT smoked ballistic canopy glass framed by dark beveled gunmetal arch + stanchions!
        add_curved_windscreen_single_pane(
            bm_glass,
            bm_metal_smooth,
            y_back=-0.26, y_front=-0.92,
            z_bot=0.80, z_top=1.22,
            half_w_back=0.24, half_w_front=0.20,
            segs_u=14, segs_v=7,
        )
        add_beveled_box(bm_metal_flat, (0.0, -0.90, 0.80), (0.42, 0.10, 0.055), bevel=0.010, rot_xyz=(0.24, 0.0, 0.0))
        for side in (-1.0, 1.0):
            add_tube_between(bm_metal_smooth, (side * 0.23, -0.27, 1.11), (side * 0.18, -0.34, 0.84), radius=0.018, segs=10)
            add_tube_between(bm_metal_smooth, (side * 0.21, -0.58, 0.96), (side * 0.21, -0.60, 0.81), radius=0.016, segs=10)

        # Forward armored headlamp housing & warm amber spotlight lens facing -Y
        add_beveled_box(bm_metal_flat, (0.0, -1.50, 0.58), (0.20, 0.18, 0.11), bevel=0.014)
        add_cylinder(bm_em_amber, (0.0, -1.59, 0.56), 0.054, 0.048, 0.032, segs=18, rot_xyz=(math.pi * 0.5, 0.0, 0.0))

        # Rear red tail-light brake marker strip across tail cowl (`Y = +1.67`)
        add_beveled_box(bm_em_red, (0.0, 1.67, 0.69), (0.28, 0.028, 0.036), bevel=0.004)

        # ==================================================================
        # G. EXPORT CLEAN ODYSSEY +Z-UP GLB (0 Flipped UVs, 0 Red Backfaces)
        # ==================================================================
        objs = [
            make_clean_obj("swoop_hull_armor", bm_armor, mat_armor, smooth=False),
            make_clean_obj("swoop_chassis_flat", bm_metal_flat, mat_metal, smooth=False),
            make_clean_obj("swoop_turbines_cannons", bm_metal_smooth, mat_metal, smooth=True),
            make_clean_obj("swoop_copper_coils", bm_copper, mat_copper, smooth=True),
            make_clean_obj("swoop_saddle_leather", bm_leather, mat_leather, smooth=True),
            make_clean_obj("swoop_windscreen", bm_glass, mat_glass, smooth=True),
            make_clean_obj("swoop_console", bm_console, mat_console, smooth=False),
            make_clean_obj("swoop_emissive_cyan", bm_em_cyan, mat_em_cyan, smooth=True),
            make_clean_obj("swoop_emissive_amber", bm_em_amber, mat_em_amber, smooth=True),
            make_clean_obj("swoop_emissive_red", bm_em_red, mat_em_red, smooth=False),
        ]

        bmin, bmax = export_odyssey_glb(objs, out_path, target_min_z=0.0)
        sx, sy, sz = bmax[0] - bmin[0], bmax[1] - bmin[1], bmax[2] - bmin[2]
        total_tris = sum(len(o.data.polygons) for o in objs)
        kb = out_path.stat().st_size / 1024.0
        print(
            f"[OK] {out_path} ({kb:.1f} KB, {total_tris} tris) | "
            f"size=({sx:.2f} x {sy:.2f} x {sz:.2f} m) | "
            f"min=({bmin[0]:+.2f},{bmin[1]:+.2f},{bmin[2]:+.2f}) "
            f"max=({bmax[0]:+.2f},{bmax[1]:+.2f},{bmax[2]:+.2f})"
        )


def main() -> None:
    argv = sys.argv[sys.argv.index("--") + 1 :] if "--" in sys.argv else []
    ap = argparse.ArgumentParser(description="Build Telos Surface Mercenary Combat Swoop GLB")
    ap.add_argument(
        "--out",
        type=Path,
        default=Path(r"C:\Users\Jack\project-redemption\pack\models\pr_tel_surf_swoop.glb"),
        help="Output GLB path",
    )
    args = ap.parse_args(argv)
    build_telos_surface_swoop(args.out)


if __name__ == "__main__":
    main()
