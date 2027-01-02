#!/usr/bin/env python3
"""
Project Redemption -- 3951 BBY Old Republic Standard-Issue Utility/Patrol Speeder (`pr_tel_surf_swoop.glb`)
(Blender 4.5 CPU-only `-t 4` + NumPy, 100% Clean-Room Procedural PBR, `extras.odyssey_z_up = true`)

Golden Art Rule -- Authentic 3951 BBY Old Republic Standard-Issue Design + Use-Driven Wear:
  - Echoes KOTOR I/II (`PLC_SwpBike1`, Republic Hammerhead-era military craft, Czerka surplus patrol
    speeders): iconic wide-bow forward stabilizer fork & outrigger steering vanes, chunky curved-faceted
    armored Republic cowling, oversized twin horizontal cylindrical ribbed ion-turbine engine pods,
    low-profile faceted 3-pane armored windscreen frame, utilitarian saddle/footplates, bolted field
    storage rack, and rugged landing skids (ZERO Earth motorcycle bubble or jet-fighter V-tail fins!).
  - Use-driven standard-issue mercenary wear (ZERO flashy racing stripes!):
      * Sun-faded surplus Republic/Czerka olive-slate & gunmetal-grey hull plating w/ subtle stencil bands
      * Mismatched field-bolted raw durasteel repair patch plates & riveted service hatches
      * Sand-blasted bare steel along leading stabilizer fork edges, handlebar grips & footplate treads
      * Heavy carbon exhaust scoring & heat-tint bronze around the cylindrical ribbed ion turbines
      * Telos coastal beach sand & dried salt-spray grime caked along ventral skids & belly cowling
  - Native KOTOR II Odyssey `+Z-up`, `-Y-forward` (canonical front matching `meshscope --front-arrow`),
    grounded cleanly at `Z = 0.0` on forged landing skids.
  - Exact gameplay anchor coordinates mirrored 1:1 in `swoop_driveby.rs` & `player_speeder.rs`:
      * Rider saddle seat anchor:  `(0.00, +0.34, 0.58)` (open straddle waist, zero thigh clipping)
      * Handlebar grip centers:    `(-0.34, -0.15, 0.98)`, `(+0.34, -0.15, 0.98)`
      * Armored footplate treads:  `(-0.46, +0.04, 0.24)`, `(+0.46, +0.04, 0.24)`
      * Twin blaster muzzles:      `(-0.46, -2.38, 0.42)`, `(+0.46, -2.38, 0.42)`
      * Twin ion-turbine nozzles:  `(-0.50, +1.84, 0.50)`, `(+0.50, +1.84, 0.50)`, `(0.00, +1.76, 0.46)`
      * Ventral repulsor pads:     `(0.00, -1.02, 0.14)`, `(0.00, +0.84, 0.14)`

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
from mathutils import Vector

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
# Procedural 3951 BBY Old Republic Surplus & Use-Driven Wear PBR Textures
# ---------------------------------------------------------------------------

def _add_scratches(h: int, w: int, seed: int, count: int = 260) -> np.ndarray:
    """Generates crisp fine linear directional metal wear, sandblasting & field scrapes."""
    rng = np.random.default_rng(seed)
    canvas = np.zeros((h, w), dtype=np.float32)
    yy, xx = np.mgrid[0:h, 0:w].astype(np.float32)
    for _ in range(count):
        x0 = rng.uniform(0, w)
        y0 = rng.uniform(0, h)
        ang = rng.uniform(-0.28, 0.28) + (math.pi * 0.5 if rng.random() < 0.28 else 0.0)
        length = rng.uniform(16.0, 96.0)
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
        val = np.clip(1.0 - d / rng.uniform(0.9, 1.6), 0.0, 1.0) * rng.uniform(0.38, 0.92)
        np.maximum(canvas[iy0:iy1, ix0:ix1], val, out=canvas[iy0:iy1, ix0:ix1])
    return canvas


def build_republic_surplus_hull_textures(size: int = 1024) -> tuple[np.ndarray, np.ndarray, np.ndarray]:
    """Authentic 3951 BBY Old Republic / Czerka standard-issue utility patrol speeder hull plating:
    sun-faded surplus military olive-slate & weathered industrial grey panels, subtle faded bone-khaki
    utility stencil striping (ZERO flashy racing stripes!), recessed bolted maintenance hatches,
    sandblasted bare-durasteel edge wear, oil streak grime, and coastal beach dust settling in seams."""
    h = w = size
    yy, xx = np.mgrid[0:h, 0:w].astype(np.float32)
    u = xx / w
    v = yy / h

    pat = fbm(h, w, seed=8101, octaves=5)
    fine = fbm(h, w, seed=8102, octaves=4)
    br = brushed_noise(h, w, seed=8103, horiz=True)
    dust_n = fbm(h, w, seed=8104, octaves=5)
    scratches = _add_scratches(h, w, seed=8105, count=360)

    height = np.full((h, w), 0.62, dtype=np.float32)
    edge_wear = np.zeros((h, w), dtype=np.float32)
    ao = np.ones((h, w), dtype=np.float32)

    # Heavy riveted Republic bulkhead plate seams (utilitarian grid, not sporty slashes)
    seams_u = [0.0, 0.24, 0.50, 0.74, 1.0]
    seams_v = [0.0, 0.25, 0.54, 0.80, 1.0]
    seam_w = 0.0052
    wear_w = 0.028
    for su in seams_u:
        d = np.minimum(np.abs(u - su), 1.0 - np.abs(u - su))
        seam_m = np.clip(1.0 - d / seam_w, 0.0, 1.0)
        height -= seam_m * 0.40
        ao *= 1.0 - seam_m * 0.55
        near_m = np.clip(1.0 - np.abs(d - seam_w * 1.5) / wear_w, 0.0, 1.0)
        edge_wear = np.maximum(edge_wear, near_m * np.clip((pat - 0.30) * 2.8, 0.0, 1.0))
    for sv in seams_v:
        d = np.minimum(np.abs(v - sv), 1.0 - np.abs(v - sv))
        seam_m = np.clip(1.0 - d / seam_w, 0.0, 1.0)
        height -= seam_m * 0.40
        ao *= 1.0 - seam_m * 0.55
        near_m = np.clip(1.0 - np.abs(d - seam_w * 1.5) / wear_w, 0.0, 1.0)
        edge_wear = np.maximum(edge_wear, near_m * np.clip((pat - 0.32) * 2.7, 0.0, 1.0))

    # Recessed Republic hex-bolts & per-panel slight factory/replacement tonal variation
    panel_tint = np.zeros((h, w), dtype=np.float32)
    for i in range(len(seams_u) - 1):
        u0, u1 = seams_u[i], seams_u[i + 1]
        for j in range(len(seams_v) - 1):
            v0, v1 = seams_v[j], seams_v[j + 1]
            plate_m = (u >= u0) & (u < u1) & (v >= v0) & (v < v1)
            tone = ((i * 5 + j * 3) % 4 - 1.5) * 0.028
            height[plate_m] += tone
            panel_tint[plate_m] = tone
            for ru in (u0 + 0.022, (u0 + u1) * 0.5, u1 - 0.022):
                for rv in (v0 + 0.022, v1 - 0.022):
                    dr = np.sqrt((u - ru) ** 2 + (v - rv) ** 2)
                    ring = np.clip(1.0 - np.abs(dr - 0.0060) / 0.0024, 0.0, 1.0)
                    cap = np.clip(1.0 - dr / 0.0048, 0.0, 1.0)
                    height -= ring * 0.18
                    height += cap * 0.14
                    ao *= 1.0 - ring * 0.38

    height += (br - 0.5) * 0.060 + (fine - 0.5) * 0.045 - scratches * 0.11
    height = np.clip(height, 0.0, 1.0)

    # Surplus Republic/Czerka weathered battleship slate-drab & muted olive-grey paint
    # (authentic KOTOR Old Republic military utility palette -- zero WWII jeep green, zero racing livery!)
    base = np.zeros((h, w, 3), dtype=np.float32)
    base[:, :, 0] = 0.30 + panel_tint * 0.85 + (pat - 0.5) * 0.09 + (br - 0.5) * 0.05
    base[:, :, 1] = 0.315 + panel_tint * 0.75 + (pat - 0.5) * 0.09 + (br - 0.5) * 0.05
    base[:, :, 2] = 0.305 + panel_tint * 0.95 + (pat - 0.5) * 0.08 + (br - 0.5) * 0.05

    # Subtle faded Old Republic utility stencil band (weathered muted sand-ochre + dark gunmetal border,
    # heavily chipped by field use -- NO bright red/yellow racing livery!)
    stencil_band = ((v > 0.33) & (v < 0.40)).astype(np.float32)
    border_band = (((v > 0.315) & (v <= 0.33)) | ((v >= 0.40) & (v < 0.415))).astype(np.float32)
    chip_mask = np.clip((pat - 0.40) * 3.0 + scratches * 1.25 + edge_wear * 1.15, 0.0, 1.0)
    stencil_m = stencil_band * (1.0 - chip_mask * 0.80)
    border_m = border_band * (1.0 - chip_mask * 0.75)

    stencil_col = np.array([0.45, 0.42, 0.34], dtype=np.float32)  # faded Republic tan-khaki stencil
    border_col = np.array([0.19, 0.21, 0.22], dtype=np.float32)   # dark charcoal-slate utility trim
    albedo = base * (1.0 - stencil_m[:, :, None]) + stencil_col[None, None, :] * stencil_m[:, :, None]
    albedo = albedo * (1.0 - border_m[:, :, None]) + border_col[None, None, :] * border_m[:, :, None]

    # Exposed bare brushed durasteel along chipped seams, bevels & sandblasted scrapes
    bare_steel_m = np.clip(edge_wear * 0.95 + scratches * 0.86, 0.0, 1.0)
    bare_steel_col = np.stack([
        0.54 + (br - 0.5) * 0.13,
        0.56 + (br - 0.5) * 0.13,
        0.58 + (br - 0.5) * 0.13,
    ], axis=-1)
    albedo = albedo * (1.0 - bare_steel_m[:, :, None]) + bare_steel_col * bare_steel_m[:, :, None]

    # Coastal Telos beach dust & oil grime settling inside panel crevices and lower wear bands
    crevice_m = np.clip((1.0 - ao) * 0.85, 0.0, 0.65)
    dust_m = np.clip(crevice_m * 0.65 + np.clip(dust_n - 0.58, 0.0, 1.0) * 0.55, 0.0, 0.48)
    oil_m = np.clip(crevice_m * 0.70 * np.clip(pat - 0.42, 0.0, 1.0) * 2.2, 0.0, 0.52)
    dust_col = np.array([0.48, 0.43, 0.34], dtype=np.float32)
    oil_col = np.array([0.10, 0.10, 0.09], dtype=np.float32)
    albedo = albedo * (1.0 - dust_m[:, :, None]) + dust_col[None, None, :] * dust_m[:, :, None]
    albedo = albedo * (1.0 - oil_m[:, :, None]) + oil_col[None, None, :] * oil_m[:, :, None]
    albedo = np.clip(albedo * (0.72 + 0.28 * ao[:, :, None]), 0.05, 0.74)

    metallic = np.clip(0.32 + bare_steel_m * 0.54 - dust_m * 0.24 - oil_m * 0.16, 0.06, 0.90)
    roughness = np.clip(0.54 + (fine - 0.5) * 0.16 - bare_steel_m * 0.26 + dust_m * 0.32 + oil_m * 0.12, 0.22, 0.92)

    normal = height_to_normal(height, strength=3.9)
    orm = np.stack([np.clip(ao, 0.24, 1.0), roughness, metallic], axis=-1)
    return albedo, normal, orm


def build_field_patch_steel_textures(size: int = 512) -> tuple[np.ndarray, np.ndarray, np.ndarray]:
    """Mismatched field-bolted surplus durasteel repair patches, maintenance hatches & stowage crate:
    weathered zinc-grey unpainted steel with heavy weld seams, wrench scrapes & oil smudges."""
    h = w = size
    yy, xx = np.mgrid[0:h, 0:w].astype(np.float32)
    u = xx / w
    v = yy / h

    pat = fbm(h, w, seed=8201, octaves=4)
    br = brushed_noise(h, w, seed=8202, horiz=False)
    scratches = _add_scratches(h, w, seed=8203, count=210)

    border = np.minimum(np.minimum(u, 1.0 - u), np.minimum(v, 1.0 - v))
    edge_bevel = np.clip(border / 0.035, 0.0, 1.0)
    height = np.clip(0.45 + edge_bevel * 0.20 + (br - 0.5) * 0.10 + (pat - 0.5) * 0.07 - scratches * 0.10, 0.0, 1.0)
    ao = np.clip(0.68 + edge_bevel * 0.32 - np.clip(pat - 0.56, 0.0, 1.0) * 0.26, 0.36, 1.0)

    albedo = np.zeros((h, w, 3), dtype=np.float32)
    albedo[:, :, 0] = 0.44 + (br - 0.5) * 0.10 + (pat - 0.5) * 0.08 + scratches * 0.16
    albedo[:, :, 1] = 0.45 + (br - 0.5) * 0.10 + (pat - 0.5) * 0.08 + scratches * 0.16
    albedo[:, :, 2] = 0.46 + (br - 0.5) * 0.10 + (pat - 0.5) * 0.07 + scratches * 0.16
    albedo = np.clip(albedo * (0.74 + 0.26 * ao[:, :, None]), 0.08, 0.74)

    metallic = np.clip(0.76 + scratches * 0.12 - (1.0 - ao) * 0.22, 0.44, 0.92)
    roughness = np.clip(0.38 + (pat - 0.5) * 0.18 - scratches * 0.12 + (1.0 - ao) * 0.24, 0.20, 0.78)
    normal = height_to_normal(height, strength=3.4)
    orm = np.stack([ao, roughness, metallic], axis=-1)
    return albedo, normal, orm


def build_turbine_metal_textures(size: int = 1024) -> tuple[np.ndarray, np.ndarray, np.ndarray]:
    """Forged dark gunmetal-iron ion-turbine housings, blaster shrouds, steering forks & structural frame:
    ribbed cooling grooves, heavy rear carbon exhaust soot, heat-discoloration & bare steel wear."""
    h = w = size
    yy, _ = np.mgrid[0:h, 0:w].astype(np.float32)
    v = yy / h

    pat = fbm(h, w, seed=8301, octaves=5)
    br = brushed_noise(h, w, seed=8302, horiz=True)
    scratches = _add_scratches(h, w, seed=8303, count=260)

    ribs = 0.5 + 0.5 * np.sin(v * math.tau * 34.0)
    band = ((v > 0.12) & (v < 0.86)).astype(np.float32)
    height = np.clip(0.50 + ribs * 0.16 * band + (br - 0.5) * 0.10 + (pat - 0.5) * 0.08 - scratches * 0.09, 0.0, 1.0)
    ao = np.clip(0.76 + ribs * 0.24 - np.clip(pat - 0.54, 0.0, 1.0) * 0.36, 0.30, 1.0)

    # Heavy carbon exhaust blackening & warm thermal temper tint near exhaust ends
    soot_m = np.clip((v - 0.68) / 0.28 + np.clip(pat - 0.60, 0.0, 1.0) * 0.45, 0.0, 0.78)
    heat_band = np.exp(-((v - 0.70) / 0.11) ** 2) * 0.30

    albedo = np.zeros((h, w, 3), dtype=np.float32)
    albedo[:, :, 0] = 0.24 + (br - 0.5) * 0.10 + scratches * 0.24 + heat_band * 0.16 - soot_m * 0.12
    albedo[:, :, 1] = 0.25 + (br - 0.5) * 0.10 + scratches * 0.24 + heat_band * 0.09 - soot_m * 0.13
    albedo[:, :, 2] = 0.27 + (br - 0.5) * 0.10 + scratches * 0.24 + heat_band * 0.04 - soot_m * 0.14
    albedo = np.clip(albedo * (0.68 + 0.32 * ao[:, :, None]), 0.04, 0.72)

    metallic = np.clip(0.84 + scratches * 0.08 - soot_m * 0.46, 0.28, 0.94)
    roughness = np.clip(0.36 + (pat - 0.5) * 0.16 - scratches * 0.12 + soot_m * 0.44, 0.18, 0.88)

    normal = height_to_normal(height, strength=3.6)
    orm = np.stack([ao, roughness, metallic], axis=-1)
    return albedo, normal, orm


def build_skid_coastal_grime_textures(size: int = 512) -> tuple[np.ndarray, np.ndarray, np.ndarray]:
    """Use-driven lower landing skid, ventral belly & footplate steel: rock-gouged dark iron caked
    with Telos IV coastal beach sand, pale dried salt-spray mineral crust, and mud/grime buildup."""
    h = w = size
    yy, _ = np.mgrid[0:h, 0:w].astype(np.float32)
    v = yy / h

    pat = fbm(h, w, seed=8401, octaves=5)
    fine = fbm(h, w, seed=8402, octaves=4)
    br = brushed_noise(h, w, seed=8403, horiz=True)
    scratches = _add_scratches(h, w, seed=8404, count=300)

    sand_m = np.clip((pat - 0.38) * 2.1 + (1.0 - v) * 0.26 - scratches * 0.65, 0.0, 0.78)
    salt_m = np.clip((fine - 0.58) * 2.6 * sand_m, 0.0, 0.42)
    bare_m = np.clip(scratches * 0.95, 0.0, 1.0)

    height = np.clip(0.50 + sand_m * 0.18 + (fine - 0.5) * 0.12 - scratches * 0.14, 0.0, 1.0)
    ao = np.clip(0.76 - sand_m * 0.18 + (fine - 0.5) * 0.14, 0.36, 1.0)

    iron_col = np.array([0.21, 0.22, 0.23], dtype=np.float32)
    sand_col = np.array([0.52, 0.46, 0.35], dtype=np.float32)
    salt_col = np.array([0.66, 0.64, 0.58], dtype=np.float32)
    bare_col = np.array([0.58, 0.59, 0.61], dtype=np.float32)

    albedo = np.broadcast_to(iron_col, (h, w, 3)).copy() + (br[:, :, None] - 0.5) * 0.06
    albedo = albedo * (1.0 - sand_m[:, :, None]) + sand_col[None, None, :] * sand_m[:, :, None]
    albedo = albedo * (1.0 - salt_m[:, :, None]) + salt_col[None, None, :] * salt_m[:, :, None]
    albedo = albedo * (1.0 - bare_m[:, :, None]) + bare_col[None, None, :] * bare_m[:, :, None]
    albedo = np.clip(albedo * (0.74 + 0.26 * ao[:, :, None]), 0.05, 0.74)

    metallic = np.clip(0.72 - sand_m * 0.64 + bare_m * 0.24, 0.04, 0.90)
    roughness = np.clip(0.46 + sand_m * 0.44 - bare_m * 0.24, 0.22, 0.94)
    normal = height_to_normal(height, strength=3.4)
    orm = np.stack([ao, roughness, metallic], axis=-1)
    return albedo, normal, orm


def build_copper_coil_textures(size: int = 512) -> tuple[np.ndarray, np.ndarray, np.ndarray]:
    """Oxidized bronze/copper coolant pipes, turbine collars & hydraulic actuators."""
    h = w = size
    yy, _ = np.mgrid[0:h, 0:w].astype(np.float32)
    v = yy / h
    pat = fbm(h, w, seed=8501, octaves=4)
    br = brushed_noise(h, w, seed=8502, horiz=True)

    fins = 0.5 + 0.5 * np.sin(v * math.tau * 26.0)
    height = np.clip(0.46 + fins * 0.34 + (br - 0.5) * 0.06, 0.0, 1.0)
    ao = np.clip(0.58 + fins * 0.42, 0.34, 1.0)
    oxide = np.clip((1.0 - fins) * 0.64 + np.clip(pat - 0.50, 0.0, 1.0) * 0.80, 0.0, 0.78)

    albedo = np.zeros((h, w, 3), dtype=np.float32)
    albedo[:, :, 0] = 0.58 * (1.0 - oxide * 0.52) + 0.17 * oxide + (br - 0.5) * 0.06
    albedo[:, :, 1] = 0.38 * (1.0 - oxide * 0.40) + 0.21 * oxide + (br - 0.5) * 0.05
    albedo[:, :, 2] = 0.21 * (1.0 - oxide * 0.32) + 0.16 * oxide + (br - 0.5) * 0.04
    albedo = np.clip(albedo * (0.76 + 0.24 * ao[:, :, None]), 0.06, 0.72)

    metallic = np.clip(0.84 - oxide * 0.48, 0.30, 0.92)
    roughness = np.clip(0.32 + oxide * 0.42 + (pat - 0.5) * 0.12, 0.20, 0.82)
    normal = height_to_normal(height, strength=3.6)
    orm = np.stack([ao, roughness, metallic], axis=-1)
    return albedo, normal, orm


def build_leather_textures(size: int = 512) -> tuple[np.ndarray, np.ndarray, np.ndarray]:
    """Sun-baked, creased military surplus ribbed leather utility saddle & stowage straps."""
    h = w = size
    yy, _ = np.mgrid[0:h, 0:w].astype(np.float32)
    v = yy / h
    grain = fbm(h, w, seed=8601, octaves=5)
    fine = fbm(h, w, seed=8602, octaves=4)

    rib_wave = np.abs(np.sin(v * math.pi * 8.0))
    rib_h = np.power(rib_wave, 0.38)
    height = np.clip(0.36 + rib_h * 0.40 + (grain - 0.5) * 0.14 + (fine - 0.5) * 0.08, 0.0, 1.0)
    ao = np.clip(0.56 + rib_h * 0.44, 0.38, 1.0)
    wear = np.clip((rib_h - 0.60) * 1.8 + (grain - 0.46) * 0.7, 0.0, 1.0)

    albedo = np.zeros((h, w, 3), dtype=np.float32)
    albedo[:, :, 0] = 0.20 + wear * 0.09 + (grain - 0.5) * 0.04
    albedo[:, :, 1] = 0.15 + wear * 0.06 + (grain - 0.5) * 0.03
    albedo[:, :, 2] = 0.11 + wear * 0.04 + (grain - 0.5) * 0.03
    albedo = np.clip(albedo * (0.74 + 0.26 * ao[:, :, None]), 0.05, 0.40)

    metallic = np.zeros((h, w), dtype=np.float32)
    roughness = np.clip(0.76 - wear * 0.18 + (fine - 0.5) * 0.10, 0.48, 0.92)
    normal = height_to_normal(height, strength=3.0)
    orm = np.stack([ao, roughness, metallic], axis=-1)
    return albedo, normal, orm


def build_translucent_glass_textures(size: int = 512) -> tuple[np.ndarray, np.ndarray, np.ndarray]:
    """Translucent dust-scuffed armored Republic ballistic windscreen panes (`alphaMode: BLEND`):
    clear smoked tint across viewing pane with sand-microscratches & dark rubber seal perimeter."""
    h = w = size
    yy, xx = np.mgrid[0:h, 0:w].astype(np.float32)
    u = xx / w
    v = yy / h
    pat = fbm(h, w, seed=8701, octaves=3)
    scratches = _add_scratches(h, w, seed=8702, count=56)

    edge = np.maximum(np.abs(u - 0.5) * 2.0, np.abs(v - 0.5) * 2.0)
    rim = np.clip((edge - 0.85) / 0.15, 0.0, 1.0)
    dust_rim = np.clip((edge - 0.72) / 0.28, 0.0, 1.0) * np.clip(pat - 0.42, 0.0, 1.0) * 1.4

    rgba = np.zeros((h, w, 4), dtype=np.float32)
    rgba[:, :, 0] = np.clip(0.16 + rim * 0.06 + dust_rim * 0.24 + scratches * 0.10, 0.04, 0.48)
    rgba[:, :, 1] = np.clip(0.24 + rim * 0.06 + dust_rim * 0.20 + scratches * 0.11, 0.06, 0.52)
    rgba[:, :, 2] = np.clip(0.26 + rim * 0.05 + dust_rim * 0.14 + scratches * 0.10, 0.08, 0.54)
    rgba[:, :, 3] = np.clip(0.35 + scratches * 0.14 + dust_rim * 0.22 + rim * 0.44, 0.28, 0.86)

    height = np.clip(0.5 + rim * 0.14 - scratches * 0.06, 0.0, 1.0)
    normal = height_to_normal(height, strength=1.1)
    ao = np.clip(1.0 - rim * 0.22, 0.76, 1.0)
    roughness = np.clip(0.11 + scratches * 0.16 + dust_rim * 0.35 + rim * 0.24, 0.09, 0.62)
    metallic = np.clip(0.05 + rim * 0.16, 0.04, 0.26)
    orm = np.stack([ao, roughness, metallic], axis=-1)
    return rgba, normal, orm


def build_console_textures(size: int = 512) -> tuple[np.ndarray, np.ndarray, np.ndarray, np.ndarray]:
    """Authentic Old Republic utilitarian backlit Aurebesh diagnostic console (`REP MK4` / `PATROL`)."""
    h = w = size
    yy, xx = np.mgrid[0:h, 0:w].astype(np.float32)
    u = xx / w
    v = yy / h

    pat = fbm(h, w, seed=8801, octaves=3)
    albedo = np.full((h, w, 3), 0.11, dtype=np.float32)
    albedo += (pat[:, :, None] - 0.5) * 0.03
    emissive = np.zeros((h, w, 3), dtype=np.float32)

    screen = (u > 0.07) & (u < 0.93) & (v > 0.08) & (v < 0.92)
    albedo[screen] = np.array([0.04, 0.13, 0.14], dtype=np.float32)
    emissive[screen] = np.array([0.03, 0.12, 0.13], dtype=np.float32)

    t1 = render_aurebesh_text(h, w, "REP MK4", 0.12, 0.88, 0.58, 0.82, stroke=0.010)
    t2 = render_aurebesh_text(h, w, "PATROL", 0.14, 0.86, 0.28, 0.48, stroke=0.010)
    bar_bg = (u > 0.14) & (u < 0.86) & (v > 0.12) & (v < 0.22)
    bar_fill = (u > 0.15) & (u < 0.68) & (v > 0.13) & (v < 0.21)

    cyan = np.array([0.22, 0.76, 0.78], dtype=np.float32)
    amber = np.array([0.82, 0.54, 0.16], dtype=np.float32)
    emissive += t1[:, :, None] * cyan[None, None, :]
    emissive += t2[:, :, None] * amber[None, None, :]
    emissive[bar_bg] += np.array([0.05, 0.16, 0.18], dtype=np.float32)
    emissive[bar_fill] += np.array([0.74, 0.44, 0.14], dtype=np.float32)

    emissive = np.clip(emissive, 0.0, 0.80)
    albedo = np.clip(albedo + emissive * 0.52, 0.02, 0.80)
    height = np.where(screen, 0.35, 0.72).astype(np.float32)
    normal = height_to_normal(height, strength=2.0)
    ao = np.where(screen, 0.90, 0.96).astype(np.float32)
    roughness = np.where(screen, 0.20, 0.52).astype(np.float32)
    metallic = np.where(screen, 0.08, 0.54).astype(np.float32)
    orm = np.stack([ao, roughness, metallic], axis=-1)
    return albedo, normal, orm, emissive


def build_emissive_core_textures(
    color: tuple[float, float, float],
    seed: int,
    size: int = 256,
) -> tuple[np.ndarray, np.ndarray, np.ndarray]:
    """Subdued bloom-safe textured ion-turbine / headlamp emissive core."""
    h = w = size
    yy, xx = np.mgrid[0:h, 0:w].astype(np.float32)
    u = xx / w - 0.5
    v = yy / h - 0.5
    rad = np.sqrt(u * u + v * v) * 2.0
    n = fbm(h, w, seed=seed, octaves=3)
    glow = np.clip(1.02 - rad * 0.50 + (n - 0.5) * 0.18, 0.26, 1.0)
    c = np.array(color, dtype=np.float32)
    albedo = np.clip(c[None, None, :] * glow[:, :, None], 0.05, 0.80)
    emissive = np.clip(c[None, None, :] * glow[:, :, None] * 0.94, 0.05, 0.80)
    orm = np.stack([
        np.ones((h, w), dtype=np.float32),
        np.full((h, w), 0.26, dtype=np.float32),
        np.full((h, w), 0.14, dtype=np.float32),
    ], axis=-1)
    return albedo, orm, emissive


# ---------------------------------------------------------------------------
# Sculpted Old Republic Hull, Cylindrical Ion Nacelle, Vane & Faceted Canopy Builders
# ---------------------------------------------------------------------------

def _merge_sub(dst: bmesh.types.BMesh, src: bmesh.types.BMesh) -> None:
    tmp = bpy.data.meshes.new("_tmp_or_speeder_sub")
    src.to_mesh(tmp)
    src.free()
    dst.from_mesh(tmp)
    bpy.data.meshes.remove(tmp)


def add_lofted_hull(
    bm: bmesh.types.BMesh,
    stations: list[tuple[float, list[tuple[float, float]]]],
    uv_scale: float = 0.55,
) -> None:
    """Lofts a closed, watertight sculpted Old Republic armored cowling or utility saddle along Y."""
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
            sub.faces.new([ring[ni], ring[i], vc] if reverse else [ring[i], ring[ni], vc])

    bmesh.ops.recalc_face_normals(sub, faces=sub.faces)
    auto_box_uv(sub, scale=uv_scale)
    ensure_positive_uvs(sub)
    _merge_sub(bm, sub)


def add_old_republic_ion_nacelle(
    bm_metal: bmesh.types.BMesh,
    bm_copper: bmesh.types.BMesh,
    bm_glow: bmesh.types.BMesh,
    center_xz: tuple[float, float],
    y_rear: float,
    body_len: float,
    r_body: float,
    r_rim: float,
    recess_depth: float,
    segs: int = 24,
) -> None:
    """Classic 3951 BBY Old Republic horizontal cylindrical ribbed ion-turbine engine pod!
    Features a chunky chamfered front intake shroud with recessed stator core, prominent machined
    concentric radiator ribs wrapping the cylinder barrel, external mounting collar clamps, and a
    genuinely hollow recessed rear exhaust bell with subdued ion-cyan plasma core."""
    cx, cz = center_xz
    r_in_floor = r_rim * 0.56
    r_in_lip = r_rim * 0.85
    z_rear = 0.0
    z_in = -recess_depth
    z_front = -body_len

    # Stepped, heavy-shouldered Old Republic cylindrical turbine silhouette (hollow rear exhaust!)
    profile = [
        (r_in_floor, z_in),
        (r_in_lip, z_rear - 0.018),
        (r_rim, z_rear),
        (r_rim * 1.08, z_rear - 0.07),
        (r_rim * 0.94, z_rear - 0.18),
        (r_body * 0.98, z_rear - 0.28),
        (r_body * 1.04, z_rear - 0.34),
        (r_body * 1.04, z_front + 0.26),
        (r_body * 0.96, z_front + 0.16),
        (r_body * 1.02, z_front + 0.08),  # front intake lip ring
        (r_body * 0.82, z_front),
        (r_body * 0.62, z_front + 0.09),  # recessed forward turbine intake dish!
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
    # Prominent concentric Old Republic cylindrical turbine cooling collars
    n_ribs = 5
    for ri in range(n_ribs):
        ry = y_rear - 0.36 - ri * ((body_len - 0.62) / max(1, n_ribs - 1))
        add_torus_ring(
            bm_copper if ri in (1, 3) else bm_metal,
            center=(cx, ry, cz),
            major_r=r_body * 1.055,
            minor_r=0.018,
            major_segs=segs,
            minor_segs=8,
            rot_xyz=(math.pi * 0.5, 0.0, 0.0),
        )
    # Forward turbine hub spinner cone & radial intake stator blades (`Y = y_rear - body_len`)
    y_in = y_rear - body_len + 0.05
    add_cylinder(
        bm_copper,
        center=(cx, y_in, cz),
        r1=r_body * 0.26,
        r2=r_body * 0.08,
        depth=0.12,
        segs=16,
        rot_xyz=(math.pi * 0.5, 0.0, 0.0),
    )
    for si in range(6):
        ang = si * (math.pi / 3.0)
        sx = cx + math.cos(ang) * (r_body * 0.72)
        sz = cz + math.sin(ang) * (r_body * 0.72)
        add_tube_between(bm_metal, (cx, y_in + 0.02, cz), (sx, y_in + 0.02, sz), radius=0.011, segs=6)

    # Rear recessed glowing ion plasma core
    add_cylinder(
        bm_glow,
        center=(cx, y_rear - recess_depth + 0.04, cz),
        r1=r_in_floor * 0.90,
        r2=r_in_floor * 0.70,
        depth=0.06,
        segs=segs,
        rot_xyz=(-math.pi * 0.5, 0.0, 0.0),
    )
    # Heavy bolted thrust-vectoring guard struts around exhaust rim
    for ai in range(4):
        ang = math.radians(45 + ai * 90)
        ox = cx + math.cos(ang) * (r_body * 0.98)
        oz = cz + math.sin(ang) * (r_body * 0.98)
        ix = cx + math.cos(ang) * (r_rim * 1.03)
        iz = cz + math.sin(ang) * (r_rim * 1.03)
        add_tube_between(bm_metal, (ox, y_rear - 0.34, oz), (ix, y_rear - 0.03, iz), radius=0.015, segs=8)


def add_republic_stabilizer_vane(
    bm_hull: bmesh.types.BMesh,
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
    thick_root: float = 0.070,
    thick_tip: float = 0.032,
) -> None:
    """Chunky, faceted Old Republic horizontal steering stabilizer vane (thick beveled utility
    control flap with heavy gunmetal hinge bracket, actuator rod & armored tip bumper -- NOT thin wings!)."""
    sub = bmesh.new()
    v_span = Vector((side * (tip_x - root_x), 0.0, tip_z - root_z))
    n_unit = Vector((v_span.z, 0.0, -v_span.x)).normalized()
    if side < 0:
        n_unit = -n_unit

    def vane_ring(cx: float, y0: float, y1: float, cz: float, half_t: float) -> list[bmesh.types.BMVert]:
        ym1 = y0 + (y1 - y0) * 0.22
        ym2 = y0 + (y1 - y0) * 0.78
        return [
            sub.verts.new(Vector((cx, y0, cz))),
            sub.verts.new(Vector((cx, ym1, cz)) + n_unit * half_t),
            sub.verts.new(Vector((cx, ym2, cz)) + n_unit * (half_t * 0.88)),
            sub.verts.new(Vector((cx, y1, cz))),
            sub.verts.new(Vector((cx, ym2, cz)) - n_unit * (half_t * 0.88)),
            sub.verts.new(Vector((cx, ym1, cz)) - n_unit * half_t),
        ]

    s0 = vane_ring(side * root_x, root_y0, root_y1, root_z, thick_root * 0.5)
    s1 = vane_ring(side * tip_x, tip_y0, tip_y1, tip_z, thick_tip * 0.5)
    n = len(s0)
    for i in range(n):
        ni = (i + 1) % n
        sub.faces.new([s0[i], s0[ni], s1[ni], s1[i]])
    for ring, rev in ((s0, True), (s1, False)):
        c = sum((v.co for v in ring), Vector((0, 0, 0))) / n
        vc = sub.verts.new(c)
        for i in range(n):
            ni = (i + 1) % n
            sub.faces.new([ring[ni], ring[i], vc] if rev else [ring[i], ring[ni], vc])

    bmesh.ops.recalc_face_normals(sub, faces=sub.faces)
    auto_box_uv(sub, scale=0.80)
    ensure_positive_uvs(sub)
    _merge_sub(bm_hull, sub)

    # Heavy bolted hinge knuckle & armored outer bumper rail
    add_beveled_box(
        bm_metal,
        (side * root_x, (root_y0 + root_y1) * 0.5, root_z),
        (0.095, abs(root_y1 - root_y0) * 0.78, 0.088),
        bevel=0.008,
    )
    add_tube_between(
        bm_metal,
        (side * tip_x, tip_y0 - 0.02, tip_z),
        (side * tip_x, tip_y1 + 0.02, tip_z),
        radius=0.020,
        segs=10,
    )


def add_faceted_republic_windscreen(
    bm_glass: bmesh.types.BMesh,
    bm_frame: bmesh.types.BMesh,
) -> None:
    """Utilitarian 3951 BBY Old Republic 3-pane armored trapezoidal ballistic windscreen framed in
    heavy bolted dark durasteel struts (replaces any sport-bike rounded bubble canopy!)."""
    # 4 corner columns of a low-profile angular Republic armored windshield (left, mid-L, mid-R, right)
    bot_pts = [
        Vector((-0.31, -0.58, 0.82)),
        Vector((-0.17, -0.84, 0.81)),
        Vector((+0.17, -0.84, 0.81)),
        Vector((+0.31, -0.58, 0.82)),
    ]
    top_pts = [
        Vector((-0.27, -0.34, 1.09)),
        Vector((-0.15, -0.44, 1.14)),
        Vector((+0.15, -0.44, 1.14)),
        Vector((+0.27, -0.34, 1.09)),
    ]

    sub = bmesh.new()
    uv_layer = sub.loops.layers.uv.verify()
    for p_idx in range(3):
        b0 = sub.verts.new(bot_pts[p_idx])
        b1 = sub.verts.new(bot_pts[p_idx + 1])
        t1 = sub.verts.new(top_pts[p_idx + 1])
        t0 = sub.verts.new(top_pts[p_idx])
        f = sub.faces.new([b0, b1, t1, t0])
        for lp, uv in zip(f.loops, [(0.0, 0.0), (1.0, 0.0), (1.0, 1.0), (0.0, 1.0)]):
            lp[uv_layer].uv = uv
    bmesh.ops.recalc_face_normals(sub, faces=sub.faces)
    ensure_positive_uvs(sub)
    _merge_sub(bm_glass, sub)

    # Heavy tubular Republic armored windshield frame bars & corner mullions
    add_swept_polyline(bm_frame, [tuple(p) for p in top_pts], wx=0.032, wy=0.032, uv_scale=1.2)
    add_swept_polyline(bm_frame, [tuple(p) for p in bot_pts], wx=0.036, wy=0.036, uv_scale=1.2)
    for b, t in zip(bot_pts, top_pts):
        add_tube_between(bm_frame, tuple(b), tuple(t), radius=0.020, segs=10)
    # Sloped armored coaming fairing smoothly anchoring the windshield base into the nose cowling
    add_beveled_box(bm_frame, (0.0, -0.78, 0.80), (0.48, 0.22, 0.068), bevel=0.012, rot_xyz=(0.24, 0.0, 0.0))
    # Protective side cockpit roll-bars sweeping from outer windshield posts back down to chassis waist
    for side in (-1.0, 1.0):
        add_tube_between(bm_frame, (side * 0.27, -0.34, 1.09), (side * 0.31, -0.18, 0.78), radius=0.019, segs=10)
        add_tube_between(bm_frame, (side * 0.31, -0.58, 0.82), (side * 0.31, -0.18, 0.78), radius=0.017, segs=10)
        add_beveled_box(
            bm_frame,
            (side * 0.27, -0.66, 0.81),
            (0.11, 0.26, 0.062),
            bevel=0.010,
            rot_xyz=(0.14, side * 0.12, side * 0.42),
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
# Hero 3951 BBY Old Republic Standard-Issue Speeder Assembly (`pr_tel_surf_swoop.glb`)
# ---------------------------------------------------------------------------

def build_telos_surface_swoop(out_path: Path) -> None:
    clear_scene()
    with tempfile.TemporaryDirectory(prefix="pr_tel_or_speeder_tex_") as tmp_s:
        tmp_dir = Path(tmp_s)

        # 1. Synthesize authentic 3951 BBY Old Republic surplus & use-driven PBR materials
        hull_alb, hull_nrm, hull_orm = build_republic_surplus_hull_textures(1024)
        mat_hull = make_pbr_mat("or_speeder_hull_surplus", tmp_dir, hull_alb, hull_nrm, hull_orm)

        patch_alb, patch_nrm, patch_orm = build_field_patch_steel_textures(512)
        mat_patch = make_pbr_mat("or_speeder_field_patch", tmp_dir, patch_alb, patch_nrm, patch_orm)

        turb_alb, turb_nrm, turb_orm = build_turbine_metal_textures(1024)
        mat_metal = make_pbr_mat("or_speeder_turbine_metal", tmp_dir, turb_alb, turb_nrm, turb_orm)

        skid_alb, skid_nrm, skid_orm = build_skid_coastal_grime_textures(512)
        mat_skids = make_pbr_mat("or_speeder_coastal_skids", tmp_dir, skid_alb, skid_nrm, skid_orm)

        cop_alb, cop_nrm, cop_orm = build_copper_coil_textures(512)
        mat_copper = make_pbr_mat("or_speeder_copper_coil", tmp_dir, cop_alb, cop_nrm, cop_orm)

        lth_alb, lth_nrm, lth_orm = build_leather_textures(512)
        mat_leather = make_pbr_mat("or_speeder_utility_leather", tmp_dir, lth_alb, lth_nrm, lth_orm)

        gls_rgba, gls_nrm, gls_orm = build_translucent_glass_textures(512)
        mat_glass = make_pbr_mat(
            "or_speeder_armored_glass",
            tmp_dir,
            gls_rgba,
            gls_nrm,
            gls_orm,
            alpha_mode="BLEND",
            double_sided=True,
        )

        con_alb, con_nrm, con_orm, con_em = build_console_textures(512)
        mat_console = make_pbr_mat(
            "or_speeder_console", tmp_dir, con_alb, con_nrm, con_orm,
            emissive=np.clip(con_em, 0.0, 0.72), emissive_strength=0.72,
        )

        cy_alb, cy_orm, cy_em = build_emissive_core_textures((0.26, 0.68, 0.72), seed=8901)
        mat_em_cyan = make_pbr_mat(
            "or_speeder_ion_cyan", tmp_dir, cy_alb, orm=cy_orm,
            emissive=np.clip(cy_em, 0.0, 0.72), emissive_strength=0.72,
        )

        am_alb, am_orm, am_em = build_emissive_core_textures((0.72, 0.56, 0.22), seed=8902)
        mat_em_amber = make_pbr_mat(
            "or_speeder_headlamp_amber", tmp_dir, am_alb, orm=am_orm,
            emissive=np.clip(am_em, 0.0, 0.72), emissive_strength=0.72,
        )

        rd_alb, rd_orm, rd_em = build_emissive_core_textures((0.70, 0.16, 0.12), seed=8903)
        mat_em_red = make_pbr_mat(
            "or_speeder_marker_red", tmp_dir, rd_alb, orm=rd_orm,
            emissive=np.clip(rd_em, 0.0, 0.72), emissive_strength=0.72,
        )

        bm_hull = bmesh.new()
        bm_patch = bmesh.new()
        bm_metal_flat = bmesh.new()
        bm_metal_smooth = bmesh.new()
        bm_skids = bmesh.new()
        bm_copper = bmesh.new()
        bm_leather = bmesh.new()
        bm_glass = bmesh.new()
        bm_console = bmesh.new()
        bm_em_cyan = bmesh.new()
        bm_em_amber = bmesh.new()
        bm_em_red = bmesh.new()

        # ==================================================================
        # A. CHUNKY CURVED-FACETED 3951 BBY OLD REPUBLIC ARMORED COWLING & CHASSIS
        #    Broad rounded-chamfered Hammerhead/PLC_SwpBike1 shoulders forward (`Y = -1.52..-0.24`),
        #    clean open utility straddle bay (`Y = 0.00..+0.64`, `w_mid = 0.19` for zero thigh clip),
        #    and sturdy low-slung armored rear reactor bulkhead (`Y = +0.68..+1.70`).
        # ==================================================================
        def or_bulkhead_ring(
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
            (-1.54, or_bulkhead_ring(0.20, 0.28, 0.18, 0.34, 0.42, 0.56, 0.62)),  # sturdy blunt Old Republic armored prow!
            (-1.14, or_bulkhead_ring(0.28, 0.42, 0.26, 0.26, 0.38, 0.68, 0.78)),  # broad rounded armored nose cowling
            (-0.72, or_bulkhead_ring(0.32, 0.48, 0.30, 0.23, 0.36, 0.74, 0.85)),  # chunky Republic utility shoulders
            (-0.26, or_bulkhead_ring(0.26, 0.36, 0.24, 0.22, 0.35, 0.70, 0.82)),  # armored cockpit shroud cowling
            (0.04,  or_bulkhead_ring(0.16, 0.20, 0.17, 0.22, 0.33, 0.50, 0.57)),  # open straddle knee cutout!
            (0.34,  or_bulkhead_ring(0.16, 0.19, 0.16, 0.22, 0.32, 0.47, 0.52)),  # rider saddle spine (`(0,0.34,0.58)`)
            (0.66,  or_bulkhead_ring(0.22, 0.30, 0.22, 0.22, 0.34, 0.58, 0.68)),  # reactor firewall rise
            (1.16,  or_bulkhead_ring(0.30, 0.40, 0.28, 0.24, 0.36, 0.68, 0.77)),  # blocky armored rear reactor housing
            (1.66,  or_bulkhead_ring(0.24, 0.34, 0.24, 0.28, 0.40, 0.64, 0.72)),  # flat utilitarian rear transom (+Y)
        ]
        add_lofted_hull(bm_hull, hull_stations, uv_scale=0.52)

        # Heavy beveled Old Republic nose glacis hood + ribbed maintenance access hatch!
        add_tapered_box(
            bm_hull,
            center=(0.0, -0.98, 0.82),
            bot_xy=(0.56, 0.74),
            top_xy=(0.42, 0.56),
            height=0.075,
            rot_xyz=(0.15, 0.0, 0.0),
        )
        # Field-bolted unpainted durasteel maintenance hatch & starboard battle-repair patch plate!
        add_beveled_box(bm_patch, (0.0, -1.16, 0.80), (0.34, 0.34, 0.030), bevel=0.006, rot_xyz=(0.18, 0.0, 0.0))
        add_beveled_box(
            bm_patch,
            (0.45, -0.78, 0.56),
            (0.045, 0.44, 0.22),
            bevel=0.006,
            rot_xyz=(0.0, 0.14, -0.06),
        )
        # Port side armored cheek cowling & recessed louver radiator vents (classic Republic military detailing)
        for side in (-1.0, 1.0):
            add_beveled_box(
                bm_hull,
                (side * 0.43, -0.74, 0.56),
                (0.14, 0.68, 0.28),
                bevel=0.018,
                rot_xyz=(0.0, side * 0.12, -side * 0.06),
            )
            add_louver_vent(
                bm_metal_flat,
                bm_copper,
                center=(side * 0.51, -0.74, 0.54),
                width=0.38,
                height=0.14,
                depth=0.034,
                n_slats=5,
                rot_xyz=(0.0, 0.0, -side * math.pi * 0.5),
            )
            # Sand-scoured lower belly cheek guard plates
            add_beveled_box(
                bm_skids,
                (side * 0.34, -0.82, 0.26),
                (0.14, 0.72, 0.08),
                bevel=0.010,
                rot_xyz=(0.0, side * -0.22, 0.0),
            )

        # ==================================================================
        # B. ICONIC KOTOR WIDE-BOW FORWARD STEERING STABILIZER FORK & VANES
        #    The #1 unmistakable 3951 BBY Old Republic speeder silhouette (`PLC_SwpBike1` / `v_swoop1`):
        #    heavy bowed twin outrigger arms sweeping wide outward & forward, joined by a curved
        #    armored front stabilizer bow bumper + chunky trapezoidal Republic steering vanes!
        # ==================================================================
        for side in (-1.0, 1.0):
            # Wide bowed upper outrigger arm (sweeps cleanly outward to X = +/-0.64 then curves inward to +/-0.56!)
            bow_upper = [
                (side * 0.38, -0.86, 0.60),
                (side * 0.58, -1.28, 0.59),
                (side * 0.64, -1.78, 0.58),
                (side * 0.55, -2.26, 0.57),
            ]
            add_swept_polyline(bm_hull, bow_upper, wx=0.095, wy=0.102, uv_scale=0.60)
            # Heavy lower forged steel reinforcement bow strut + vertical cross-gussets
            bow_lower = [
                (side * 0.30, -0.96, 0.36),
                (side * 0.52, -1.46, 0.44),
                (side * 0.54, -2.14, 0.47),
            ]
            add_swept_polyline(bm_skids, bow_lower, wx=0.044, wy=0.044, uv_scale=0.80)
            add_tube_between(bm_metal_smooth, (side * 0.58, -1.32, 0.58), (side * 0.50, -1.40, 0.44), radius=0.024, segs=10)
            add_tube_between(bm_metal_smooth, (side * 0.62, -1.86, 0.57), (side * 0.54, -1.88, 0.46), radius=0.022, segs=10)
            # Hydraulic copper-steel steering vane actuator link
            add_tube_between(bm_copper, (side * 0.42, -1.48, 0.56), (side * 0.62, -1.82, 0.58), radius=0.015, segs=8)

            # Chunky canted Old Republic outboard steering stabilizer vane plates (classic KOTOR bevel!)
            add_republic_stabilizer_vane(
                bm_hull,
                bm_metal_flat,
                side=side,
                root_y0=-2.26, root_y1=-1.72,
                tip_y0=-2.22, tip_y1=-1.78,
                root_x=0.58, root_z=0.58,
                tip_x=0.82, tip_z=0.65,
                thick_root=0.084,
                thick_tip=0.044,
            )

        # Curved Old Republic front bow stabilizer tie-bar & rugged bumper guard (`Y = -2.26..-1.62`)
        front_bow_arc = [
            (-0.55, -2.24, 0.57),
            (-0.32, -2.35, 0.57),
            (0.00,  -2.38, 0.57),
            (+0.32, -2.35, 0.57),
            (+0.55, -2.24, 0.57),
        ]
        add_swept_polyline(bm_metal_flat, front_bow_arc, wx=0.058, wy=0.064, uv_scale=0.85)
        add_beveled_box(bm_metal_flat, (0.0, -1.66, 0.56), (1.16, 0.12, 0.072), bevel=0.012)
        add_beveled_box(bm_patch, (0.0, -1.66, 0.61), (0.38, 0.16, 0.040), bevel=0.006)
        # Central Old Republic repulsor stabilizer manifold + bolted tie-flanges inside front fork bay
        add_beveled_box(bm_hull, (0.0, -1.86, 0.55), (0.28, 0.44, 0.088), bevel=0.012)
        add_beveled_box(bm_copper, (0.0, -1.88, 0.55), (0.32, 0.24, 0.054), bevel=0.006)
        for side in (-1.0, 1.0):
            add_beveled_box(bm_metal_flat, (side * 0.55, -1.66, 0.56), (0.14, 0.18, 0.10), bevel=0.008)
            add_tube_between(bm_copper, (side * 0.14, -1.86, 0.55), (side * 0.52, -1.96, 0.56), radius=0.014, segs=8)
        # Compact Republic forward proximity sensor array on the crossbar
        add_cylinder(bm_metal_smooth, (0.0, -1.66, 0.67), 0.044, 0.032, 0.09, segs=16)
        add_tube_between(bm_copper, (0.0, -1.68, 0.69), (0.0, -2.08, 0.69), radius=0.011, segs=8, r1=0.006)

        # ==================================================================
        # C. BOLT-ON STANDARD-ISSUE TWIN REPEATING BLASTER CANNONS
        #    Exact muzzle coordinates preserved: `(-0.46, -2.38, 0.42)` & `(+0.46, -2.38, 0.42)`!
        # ==================================================================
        for side in (-1.0, 1.0):
            cx = side * 0.46
            cz = 0.42
            # Heavy gunmetal underside pylon bracket bolting cannon to the bowed fork
            add_beveled_box(bm_metal_flat, (cx, -1.24, 0.50), (0.11, 0.28, 0.12), bevel=0.010)
            add_beveled_box(bm_metal_flat, (cx, -1.22, cz), (0.14, 0.58, 0.14), bevel=0.014)
            # Utilitarian armored power-pack magazine box w/ recessed indicator strip
            add_beveled_box(bm_patch, (cx, -1.20, cz - 0.092), (0.11, 0.36, 0.078), bevel=0.008)
            add_beveled_box(bm_em_red, (cx + side * 0.048, -1.20, cz - 0.092), (0.012, 0.12, 0.016), bevel=0.002)

            # Stepped heavy industrial blaster barrel extending cleanly to `Y = -2.38`
            barrel_profile = [
                (0.060, 0.00),
                (0.060, 0.20),
                (0.047, 0.24),
                (0.047, 0.66),
                (0.038, 0.70),
                (0.038, 0.85),
                (0.054, 0.88),  # thick slotted Old Republic flash suppressor
                (0.054, 0.96),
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
            # Heavy perforated cooling shroud rails + copper heat rings
            for ang_deg in (40, 140, 220, 320):
                a = math.radians(ang_deg)
                rx = cx + math.cos(a) * 0.056
                rz = cz + math.sin(a) * 0.056
                add_tube_between(bm_metal_smooth, (rx, -1.58, rz), (rx, -2.14, rz), radius=0.010, segs=8)
            for fi in range(5):
                fy = -1.62 - fi * 0.092
                add_torus_ring(
                    bm_copper if fi % 2 == 0 else bm_metal_smooth,
                    center=(cx, fy, cz),
                    major_r=0.053,
                    minor_r=0.009,
                    major_segs=18,
                    minor_segs=8,
                    rot_xyz=(math.pi * 0.5, 0.0, 0.0),
                )
            add_cylinder(
                bm_em_red,
                center=(cx, -2.368, cz),
                r1=0.022, r2=0.018, depth=0.020, segs=16,
                rot_xyz=(math.pi * 0.5, 0.0, 0.0),
            )
            # Flexible copper power feed conduit looping from nose bulkhead to breech
            add_tube_between(bm_copper, (side * 0.36, -0.64, 0.44), (cx, -0.98, cz), radius=0.020, segs=10)

        # ==================================================================
        # D. OVERSIZED TWIN CYLINDRICAL RIBBED OLD REPUBLIC ION-TURBINE NACELLES
        #    Flanking the rear reactor housing (`(+/-0.50, +1.84, 0.50)`, `r = 0.215 m`) --
        #    ZERO jet-fighter V-tail fins! Pure classic KOTOR cylindrical turbine industrial power!
        # ==================================================================
        for side in (-1.0, 1.0):
            nx = side * 0.50
            nz = 0.50
            add_old_republic_ion_nacelle(
                bm_metal_smooth,
                bm_copper,
                bm_em_cyan,
                center_xz=(nx, nz),
                y_rear=1.84,
                body_len=1.22,  # tucked cleanly aft of rider legs (`Y = +0.62..+1.84`)!
                r_body=0.205,
                r_rim=0.175,
                recess_depth=0.30,
                segs=24,
            )
            # Heavy horizontal structural pylon strapping each turbine pod to the rear hull
            add_beveled_box(bm_hull, (side * 0.32, 1.18, 0.52), (0.28, 0.72, 0.18), bevel=0.016)
            add_beveled_box(bm_patch, (side * 0.34, 1.18, 0.62), (0.20, 0.52, 0.036), bevel=0.006)
            # External braided coolant & fuel transfer pipes feeding into the reactor deck
            add_tube_between(bm_copper, (side * 0.26, 0.78, 0.62), (nx, 0.94, 0.69), radius=0.022, segs=10)
            add_tube_between(bm_metal_smooth, (side * 0.26, 1.38, 0.64), (nx, 1.46, 0.69), radius=0.018, segs=10)
            # Short, sturdy low-profile horizontal rear guard bumper plates (NO tall jet fins!)
            add_beveled_box(
                bm_hull,
                (side * 0.66, 1.50, 0.52),
                (0.14, 0.52, 0.055),
                bevel=0.008,
                rot_xyz=(0.0, side * -0.10, 0.0),
            )

        # Recessed central auxiliary repulsor vent on rear transom (`(0.0, +1.76, 0.46)`)
        add_old_republic_ion_nacelle(
            bm_metal_smooth,
            bm_copper,
            bm_em_cyan,
            center_xz=(0.0, 0.46),
            y_rear=1.76,
            body_len=0.42,
            r_body=0.145,
            r_rim=0.125,
            recess_depth=0.20,
            segs=20,
        )

        # Rear utilitarian bolted field cargo/equipment rack + lashed ammo/tool pack on reactor deck!
        # Immediately distinguishes a working standard-issue patrol speeder from a custom racing swoop!
        add_beveled_box(bm_metal_flat, (0.0, 1.24, 0.78), (0.50, 0.64, 0.036), bevel=0.006)
        for side in (-1.0, 1.0):
            add_tube_between(bm_metal_smooth, (side * 0.24, 0.94, 0.80), (side * 0.24, 1.54, 0.80), radius=0.014, segs=8)
            add_tube_between(bm_metal_smooth, (side * 0.24, 0.94, 0.80), (side * 0.24, 0.94, 0.92), radius=0.014, segs=8)
            add_tube_between(bm_metal_smooth, (side * 0.24, 1.54, 0.80), (side * 0.24, 1.54, 0.92), radius=0.014, segs=8)
            add_tube_between(bm_metal_smooth, (side * 0.24, 0.94, 0.92), (side * 0.24, 1.54, 0.92), radius=0.014, segs=8)
        # Bolted surplus utility tool/power-cell crate + leather lashing straps
        add_beveled_box(bm_patch, (0.0, 1.24, 0.89), (0.40, 0.46, 0.19), bevel=0.014)
        for sy in (1.10, 1.38):
            add_beveled_box(bm_leather, (0.0, sy, 0.90), (0.43, 0.048, 0.21), bevel=0.005)
        # Low-profile dorsal heat-sink shroud ribs flanking cargo deck (classic KOTOR industrial massing)
        for side in (-1.0, 1.0):
            add_beveled_box(bm_copper, (side * 0.20, 0.26, 0.34), (0.08, 0.56, 0.12), bevel=0.008)
            add_tube_between(bm_copper, (side * 0.22, -0.46, 0.32), (side * 0.26, 0.76, 0.36), radius=0.020, segs=10)
            add_tube_between(bm_skids, (side * 0.20, -0.58, 0.26), (side * 0.24, 0.80, 0.28), radius=0.016, segs=10)

        # ==================================================================
        # E. VENTRAL REPULSOR PADS, COASTAL-GRIMED SKIDS & ARMORED FOOTPLATES
        #    Exact footpeg & repulsor anchors preserved: `(+/-0.46, +0.04, 0.24)`, `(0, -1.02/+0.84, 0.14)`!
        # ==================================================================
        for ry, rr in ((-1.02, 0.22), (0.84, 0.25)):
            add_torus_ring(bm_skids, (0.0, ry, 0.17), major_r=rr, minor_r=0.036, major_segs=24, minor_segs=10)
            add_cylinder(bm_em_cyan, (0.0, ry, 0.155), rr * 0.76, rr * 0.80, 0.035, segs=22)

        for side in (-1.0, 1.0):
            sx = side * 0.38
            # Heavy rectangular-section sand-dusted Republic landing skids (`Z = 0.00..0.062`)
            add_beveled_box(bm_skids, (sx, 0.06, 0.031), (0.072, 1.94, 0.062), bevel=0.008)
            add_beveled_box(bm_skids, (sx, -0.98, 0.082), (0.068, 0.28, 0.052), bevel=0.007, rot_xyz=(-0.40, 0.0, 0.0))
            add_tube_between(bm_skids, (sx, -0.66, 0.05), (side * 0.22, -0.54, 0.26), radius=0.028, segs=10)
            add_tube_between(bm_skids, (sx, 0.70, 0.05), (side * 0.24, 0.60, 0.26), radius=0.028, segs=10)
            # Transverse skid tie-beam
            add_beveled_box(bm_skids, (0.0, -0.56, 0.06), (0.76, 0.055, 0.040), bevel=0.005)
            add_beveled_box(bm_skids, (0.0, 0.64, 0.06), (0.76, 0.055, 0.040), bevel=0.005)

            # Rugged armored steel utility footplate stirrups (`X = +/-0.46, Y = +0.04, Z = 0.24`)
            add_tube_between(bm_skids, (side * 0.18, 0.04, 0.25), (side * 0.56, 0.04, 0.24), radius=0.024, segs=12)
            add_tube_between(bm_skids, (side * 0.20, 0.18, 0.33), (side * 0.48, 0.06, 0.24), radius=0.017, segs=10)
            add_beveled_box(bm_skids, (side * 0.46, 0.04, 0.24), (0.22, 0.18, 0.036), bevel=0.005)
            add_beveled_box(bm_hull, (side * 0.46, -0.06, 0.30), (0.20, 0.032, 0.11), bevel=0.006, rot_xyz=(-0.20, 0.0, 0.0))
            add_beveled_box(bm_metal_flat, (side * 0.46, 0.13, 0.27), (0.18, 0.024, 0.065), bevel=0.004)

        # ==================================================================
        # F. UTILITARIAN MILITARY SADDLE, HANDLEBAR YOKE, CONSOLE & 3-PANE ARMORED GLASS
        #    Exact saddle & grip anchors preserved: `(0, +0.34, 0.58)` & `(+/-0.34, -0.15, 0.98)`!
        # ==================================================================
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
            (-0.10, saddle_ring(0.15, 0.17, 0.55, 0.64, 0.022)),
            (0.06,  saddle_ring(0.17, 0.20, 0.51, 0.58, 0.018)),
            (0.24,  saddle_ring(0.22, 0.24, 0.49, 0.57, 0.015)),
            (0.42,  saddle_ring(0.23, 0.25, 0.50, 0.58, 0.018)),  # seat anchor `(0, +0.34, 0.58)`
            (0.62,  saddle_ring(0.22, 0.24, 0.55, 0.68, 0.022)),
            (0.80,  saddle_ring(0.19, 0.22, 0.64, 0.78, 0.024)),  # rugged padded utility backrest
        ]
        add_lofted_hull(bm_leather, saddle_stations, uv_scale=1.10)
        for side in (-1.0, 1.0):
            add_tube_between(bm_metal_smooth, (side * 0.20, 0.02, 0.50), (side * 0.22, 0.74, 0.63), radius=0.019, segs=10)
            add_beveled_box(bm_leather, (side * 0.24, -0.14, 0.55), (0.045, 0.30, 0.14), bevel=0.010, rot_xyz=(0.0, side * 0.14, side * -0.12))

        # Utilitarian armored instrument shroud + backlit Aurebesh `REP MK4 / PATROL` console!
        add_beveled_box(bm_metal_flat, (0.0, -0.40, 0.85), (0.42, 0.26, 0.12), bevel=0.014, rot_xyz=(0.48, 0.0, 0.0))
        add_quad_panel(bm_console, (0.0, -0.31, 0.905), width=0.30, height=0.15, rot_xyz=(0.48, 0.0, math.pi))

        # Heavy Old Republic twin steering yoke risers & leather-wrapped grips (`(+/-0.34, -0.15, 0.98)`)
        for side in (-1.0, 1.0):
            add_tube_between(bm_metal_smooth, (side * 0.14, -0.36, 0.78), (side * 0.19, -0.26, 0.97), radius=0.024, segs=12)
            add_tube_between(bm_metal_smooth, (side * 0.19, -0.26, 0.97), (side * 0.39, -0.13, 0.98), radius=0.021, segs=12)
            add_tube_between(bm_leather, (side * 0.24, -0.22, 0.975), (side * 0.40, -0.115, 0.982), radius=0.026, segs=12)
            add_tube_between(bm_copper, (side * 0.25, -0.25, 0.975), (side * 0.37, -0.19, 0.978), radius=0.009, segs=8)

        # Low-profile 3-pane faceted Old Republic armored windscreen (`BLEND` translucent smoked glass!)
        add_faceted_republic_windscreen(bm_glass, bm_metal_smooth)

        # Recessed heavy-caged forward armored utility headlamp (`Y = -1.56`) + protective bars
        add_beveled_box(bm_metal_flat, (0.0, -1.48, 0.56), (0.28, 0.16, 0.14), bevel=0.014)
        add_cylinder(bm_em_amber, (0.0, -1.565, 0.55), 0.062, 0.056, 0.032, segs=18, rot_xyz=(math.pi * 0.5, 0.0, 0.0))
        for gx in (-0.04, 0.0, 0.04):
            add_tube_between(bm_metal_smooth, (gx, -1.585, 0.49), (gx, -1.585, 0.61), radius=0.006, segs=6)

        # Rear subdued brake/tail marker lamp bar on rear transom (`Y = +1.67`)
        add_beveled_box(bm_em_red, (0.0, 1.67, 0.67), (0.34, 0.028, 0.038), bevel=0.004)

        # ==================================================================
        # G. EXPORT CLEAN ODYSSEY +Z-UP GLB (0 Flipped UVs, 0 Red Backfaces)
        # ==================================================================
        objs = [
            make_clean_obj("or_speeder_hull_surplus", bm_hull, mat_hull, smooth=False),
            make_clean_obj("or_speeder_field_patches", bm_patch, mat_patch, smooth=False),
            make_clean_obj("or_speeder_chassis_flat", bm_metal_flat, mat_metal, smooth=False),
            make_clean_obj("or_speeder_turbines_cannons", bm_metal_smooth, mat_metal, smooth=True),
            make_clean_obj("or_speeder_coastal_skids", bm_skids, mat_skids, smooth=False),
            make_clean_obj("or_speeder_copper_coils", bm_copper, mat_copper, smooth=True),
            make_clean_obj("or_speeder_utility_leather", bm_leather, mat_leather, smooth=True),
            make_clean_obj("or_speeder_armored_glass", bm_glass, mat_glass, smooth=True),
            make_clean_obj("or_speeder_console", bm_console, mat_console, smooth=False),
            make_clean_obj("or_speeder_ion_cyan", bm_em_cyan, mat_em_cyan, smooth=True),
            make_clean_obj("or_speeder_headlamp_amber", bm_em_amber, mat_em_amber, smooth=True),
            make_clean_obj("or_speeder_marker_red", bm_em_red, mat_em_red, smooth=False),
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
    ap = argparse.ArgumentParser(description="Build 3951 BBY Old Republic Standard-Issue Speeder GLB")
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
