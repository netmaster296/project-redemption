#!/usr/bin/env python3
"""
Project Redemption -- Wave 5B: 003ebo Post-Polar Mid-Orbit Telos IV Ascent Skybox
& Ebon Hawk Cockpit Comm Holo-Projector Console Pedestal.

100% clean-room procedural 3951 BBY Star Wars PBR asset generator (Blender 4.5 + NumPy).
Strictly writes inside this repository's `pack/` directory:
  1. `pack/textures/pr_tel_ascent_sky.png`  (1024x1024 POT, seamless 3D spherical panorama, bloom-safe <= 204/255)
  2. `pack/models/pr_tel_ascent_sky.glb`    (inward-facing 90m mid-orbit sky dome, exact analytical normals,
                                             odyssey_z_up=true, 0% inv UVs, 0 degenerate tris, 0 red backfaces)
  3. `pack/models/pr_ebo_holo_proj.glb`     (weathered 3951 BBY Corellian cockpit comm holo-projector pedestal,
                                             ergonomic cantilevered canon Aurebesh telemetry console, grounded Z=0.0,
                                             bloom-safe <= 0.72 cyan emitter lens & collar glow)

Usage (Blender 4.5 CPU capped):
  "C:\\Program Files\\Blender Foundation\\Blender 4.5\\blender.exe" --background -t 4 `
      --python tools\\assets\\build_telos_ascent_skybox.py -- `
      --preview-out <path_to_sky_preview_png>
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

TOOLS_DIR = Path(__file__).resolve().parent
REPO_ROOT = TOOLS_DIR.parent.parent
if str(TOOLS_DIR) not in sys.path:
    sys.path.insert(0, str(TOOLS_DIR))

from build_env_pbr_lib import (
    StarWarsMaterialCache,
    _merge_sub,
    add_beveled_box,
    add_clasp_latch,
    add_cylinder,
    add_lathe,
    add_louver_vent,
    add_quad_panel,
    add_torus_ring,
    add_tube_between,
    auto_box_uv,
    brushed_noise,
    clear_scene,
    ensure_positive_uvs,
    export_odyssey_glb,
    fbm,
    height_to_normal,
    make_mesh_obj,
    make_pbr_mat,
    render_aurebesh_text,
    save_png,
)


# ==============================================================================
# 1. PROCEDURAL 3D SPHERICAL MATH & 1024x1024 POT TELOS IV MID-ORBIT ASCENT SKY
# ==============================================================================

SKY_W = 1024
SKY_H = 1024
BLOOM_SAFE_CAP_U8 = 204  # Strictly below glow.rs 216/255 bloom threshold


def _norm(v: tuple[float, float, float]) -> np.ndarray:
    a = np.asarray(v, dtype=np.float32)
    return a / (np.linalg.norm(a) + 1e-8)


def _smoothstep(edge0: float | np.ndarray, edge1: float | np.ndarray, x: np.ndarray) -> np.ndarray:
    t = np.clip((x - edge0) / (edge1 - edge0 + 1e-8), 0.0, 1.0)
    return t * t * (3.0 - 2.0 * t)


def _hash3(ix: np.ndarray, iy: np.ndarray, iz: np.ndarray, seed: int) -> np.ndarray:
    with np.errstate(over="ignore"):
        s_term = np.uint32((seed * 1274126177) & 0xFFFFFFFF)
        n = (
            ix.astype(np.uint32) * np.uint32(374761393)
            + iy.astype(np.uint32) * np.uint32(668265263)
            + iz.astype(np.uint32) * np.uint32(2147483647)
            + s_term
        )
        n = (n ^ (n >> np.uint32(13))) * np.uint32(1274126177)
        n = n ^ (n >> np.uint32(16))
    return (n & np.uint32(0x00FFFFFF)).astype(np.float32) * (1.0 / 16777216.0)


def _value_noise_3d(x: np.ndarray, y: np.ndarray, z: np.ndarray, seed: int) -> np.ndarray:
    ix = np.floor(x).astype(np.int32)
    iy = np.floor(y).astype(np.int32)
    iz = np.floor(z).astype(np.int32)
    fx = x - ix
    fy = y - iy
    fz = z - iz
    ux = fx * fx * (3.0 - 2.0 * fx)
    uy = fy * fy * (3.0 - 2.0 * fy)
    uz = fz * fz * (3.0 - 2.0 * fz)

    n000 = _hash3(ix, iy, iz, seed)
    n100 = _hash3(ix + 1, iy, iz, seed)
    n010 = _hash3(ix, iy + 1, iz, seed)
    n110 = _hash3(ix + 1, iy + 1, iz, seed)
    n001 = _hash3(ix, iy, iz + 1, seed)
    n101 = _hash3(ix + 1, iy, iz + 1, seed)
    n011 = _hash3(ix, iy + 1, iz + 1, seed)
    n111 = _hash3(ix + 1, iy + 1, iz + 1, seed)

    nx00 = n000 + (n100 - n000) * ux
    nx10 = n010 + (n110 - n010) * ux
    nx01 = n001 + (n101 - n001) * ux
    nx11 = n011 + (n111 - n011) * ux
    nxy0 = nx00 + (nx10 - nx00) * uy
    nxy1 = nx01 + (nx11 - nx01) * uy
    return nxy0 + (nxy1 - nxy0) * uz


def _fbm_3d(
    x: np.ndarray,
    y: np.ndarray,
    z: np.ndarray,
    seed: int,
    octaves: int = 5,
    lacunarity: float = 2.08,
    gain: float = 0.50,
) -> np.ndarray:
    val = np.zeros_like(x, dtype=np.float32)
    amp = 0.5
    norm = 0.0
    freq = 1.0
    for o in range(octaves):
        val += _value_noise_3d(x * freq, y * freq, z * freq, seed + o * 97) * amp
        norm += amp
        freq *= lacunarity
        amp *= gain
    return val / max(norm, 1e-6)


def _ridged_3d(
    x: np.ndarray,
    y: np.ndarray,
    z: np.ndarray,
    seed: int,
    octaves: int = 5,
    lacunarity: float = 2.14,
    gain: float = 0.52,
) -> np.ndarray:
    val = np.zeros_like(x, dtype=np.float32)
    amp = 0.5
    norm = 0.0
    freq = 1.0
    for o in range(octaves):
        n = 1.0 - np.abs(_value_noise_3d(x * freq, y * freq, z * freq, seed + o * 131) * 2.0 - 1.0)
        val += (n * n) * amp
        norm += amp
        freq *= lacunarity
        amp *= gain
    return val / max(norm, 1e-6)


def _make_sphere_dir_grid(w: int = SKY_W, h: int = SKY_H):
    """
    Exact 3D unit-sphere grid matching pr_tel_ascent_sky.glb inward UV mapping:
      - Image column x in [0..W-1]: u = (x + 0.5) / W -> azimuth phi = (1.0 - u) * 2*pi
        Standing INSIDE the dome looking toward +Y (phi = +90 deg -> u = 0.75):
        turning RIGHT moves toward +X (phi decreasing -> u increasing), zero horizontal mirror!
      - Image row y in [0..H-1]: v = (y + 0.5) / H -> elev = +90 deg at top (y=0) down to -90 deg at bottom.
    """
    u = (np.arange(w, dtype=np.float32) + 0.5) / float(w)
    v = (np.arange(h, dtype=np.float32) + 0.5) / float(h)
    phi = (1.0 - u) * math.tau
    elev = np.radians(90.0 * (1.0 - 2.0 * v))
    cos_e = np.cos(elev)[:, None]
    sin_e = np.sin(elev)[:, None]
    cos_p = np.cos(phi)[None, :]
    sin_p = np.sin(phi)[None, :]
    dx = (cos_e * cos_p).astype(np.float32)
    dy = (cos_e * sin_p).astype(np.float32)
    dz = np.broadcast_to(sin_e, (h, w)).astype(np.float32).copy()
    return dx, dy, dz, np.degrees(np.broadcast_to(elev[:, None], (h, w))), np.broadcast_to(phi[None, :], (h, w))


def _render_stars_and_nebula(dx: np.ndarray, dy: np.ndarray, dz: np.ndarray) -> np.ndarray:
    """Deep obsidian Star Wars orbital space with subtle galactic dust lane and crisp multi-tint stars."""
    h, w = dx.shape
    img = np.zeros((h, w, 3), dtype=np.float32)
    img[:, :, 0] = 0.005
    img[:, :, 1] = 0.009
    img[:, :, 2] = 0.018

    # Tilted Galactic Rim dust band sweeping diagonally behind Citadel Station
    gn = _norm((0.44, -0.28, 0.853))
    gal_lat = np.abs(dx * gn[0] + dy * gn[1] + dz * gn[2])
    gal_band = np.exp(-((gal_lat / 0.23) ** 2))
    gal_core = np.exp(-((gal_lat / 0.085) ** 2))

    neb_lo = _fbm_3d(dx * 2.6 + 1.1, dy * 2.6 - 0.7, dz * 2.6 + 0.5, 411, octaves=4)
    neb_hi = _fbm_3d(dx * 7.2 - 1.9, dy * 7.2 + 1.3, dz * 7.2 - 0.9, 419, octaves=4)
    dust_lane = _ridged_3d(dx * 4.8 + 0.4, dy * 4.8 - 1.7, dz * 4.8, 421, octaves=4)

    neb_d = np.clip((neb_lo * 0.68 + neb_hi * 0.32) - 0.34, 0.0, 1.0) ** 1.35
    rift_cut = 1.0 - np.clip((dust_lane - 0.52) * 2.4, 0.0, 0.76) * gal_core
    img += np.array([0.030, 0.056, 0.102], dtype=np.float32) * (neb_d * (0.28 + 0.72 * gal_band) * rift_cut)[:, :, None]
    img += np.array([0.024, 0.030, 0.044], dtype=np.float32) * (np.clip(neb_hi - 0.43, 0.0, 1.0) * gal_core * rift_cut)[:, :, None]

    # Crisp pinpoint orbital stars distributed uniformly on the unit sphere (zero seam artifacts!)
    rng = np.random.default_rng(3951)
    n_stars = 3200
    z_s = rng.uniform(-1.0, 1.0, size=n_stars).astype(np.float32)
    a_s = rng.uniform(0.0, math.tau, size=n_stars).astype(np.float32)
    r_xy = np.sqrt(np.maximum(1.0 - z_s * z_s, 0.0))
    sx, sy, sz = r_xy * np.cos(a_s), r_xy * np.sin(a_s), z_s

    gal_w = np.exp(-((np.abs(sx * gn[0] + sy * gn[1] + sz * gn[2]) / 0.22) ** 2))
    keep = rng.random(n_stars) < (0.45 + 0.55 * gal_w)
    sx, sy, sz = sx[keep], sy[keep], sz[keep]

    s_phi = np.mod(np.arctan2(sy, sx), math.tau)
    s_u = np.mod(1.0 - s_phi / math.tau, 1.0)
    s_elev = np.degrees(np.arcsin(np.clip(sz, -1.0, 1.0)))
    s_v = np.clip((90.0 - s_elev) / 180.0, 0.001, 0.999)

    px = np.floor(s_u * w).astype(np.int32) % w
    py = np.clip(np.floor(s_v * h).astype(np.int32), 0, h - 1)
    mag = rng.random(len(px)).astype(np.float32) ** 3.8
    bright = 0.20 + 0.64 * mag
    tint_r = rng.random(len(px)).astype(np.float32)

    for i in range(len(px)):
        cx, cy = int(px[i]), int(py[i])
        # Keep wrap boundary columns x=0 and x=w-1 free of single-pixel asymmetric spikes
        if cx <= 1 or cx >= w - 2:
            continue
        b = float(bright[i])
        tr = float(tint_r[i])
        if tr < 0.28:
            col = np.array([0.74, 0.87, 1.00], dtype=np.float32)
        elif tr < 0.46:
            col = np.array([1.00, 0.87, 0.68], dtype=np.float32)
        else:
            col = np.array([0.92, 0.95, 1.00], dtype=np.float32)
        img[cy, cx] = np.maximum(img[cy, cx], col * b)
        if b > 0.64 and 1 <= cy < h - 1:
            halo = col * (b * 0.30)
            img[cy, cx - 1] = np.maximum(img[cy, cx - 1], halo)
            img[cy, cx + 1] = np.maximum(img[cy, cx + 1], halo)
            img[cy - 1, cx] = np.maximum(img[cy - 1, cx], halo)
            img[cy + 1, cx] = np.maximum(img[cy + 1, cx], halo)

    return img


def _box_step(val: np.ndarray, lo: float | np.ndarray, hi: float | np.ndarray, edge: float | np.ndarray) -> np.ndarray:
    """Crisp anti-aliased rectilinear architectural step function (1 inside [lo, hi], 0 outside)."""
    return _smoothstep(lo - edge, lo + edge, val) * (1.0 - _smoothstep(hi - edge, hi + edge, val))


def _render_citadel_orbital_ring(
    img: np.ndarray,
    dx: np.ndarray,
    dy: np.ndarray,
    dz: np.ndarray,
    sun: np.ndarray,
) -> np.ndarray:
    """
    Citadel Station's colossal weathered 3951 BBY durasteel orbital ring looming overhead
    across the Ebon Hawk forward cockpit canopy (+Y, elev +18..+28 deg).
    Authored with razor-sharp rectilinear architectural silhouettes: twin parallel ring decks,
    dark internal girder bay recess, boxy modular docking hubs, ventral tether masts,
    dorsal comms arrays, weathered armor plates, and pinpoint bloom-safe (<= 0.70) station lights.
    """
    n_ring = _norm((0.05, -0.35, 0.935))
    off = np.array([0.0, 0.0, -0.07], dtype=np.float32)
    rx, ry, rz = dx - off[0], dy - off[1], dz - off[2]
    rlen = np.sqrt(rx * rx + ry * ry + rz * rz) + 1e-8
    rx /= rlen
    ry /= rlen
    rz /= rlen

    signed_r = rx * n_ring[0] + ry * n_ring[1] + rz * n_ring[2]
    dist_r = np.abs(signed_r)
    u_r = _norm((n_ring[1], -n_ring[0], 0.0))
    v_r = np.cross(n_ring, u_r)
    ang_r = np.arctan2(rx * v_r[0] + ry * v_r[1] + rz * v_r[2], rx * u_r[0] + ry * u_r[1] + rz * u_r[2])

    # Perspective magnification: broader & closer straight ahead (+Y), tapering around rear
    fwd_scale = 0.58 + 0.62 * np.clip(dy * 0.5 + 0.5, 0.0, 1.0)
    bw = 0.0195 * fwd_scale
    aa = 0.0014 * fwd_scale

    # Periodic modular sector coordinate around the 14 major orbital station segments
    n_sec = 14.0
    sec_u = ((ang_r / math.tau) * n_sec) % 1.0
    sec_d = np.abs(sec_u - 0.5)  # 0 at module hub center, 0.5 at mid-span truss

    # 1. Razor-sharp upper & lower twin armored hull spine beams separated by a recessed truss bay!
    upper_beam = _box_step(signed_r, bw * 0.28, bw * 0.72, aa)
    lower_beam = _box_step(signed_r, -bw * 0.72, -bw * 0.28, aa)
    # Recessed interior girder bay between the two beams (diagonal/vertical structural struts)
    truss_u = ((ang_r / math.tau) * 168.0) % 1.0
    truss_vert = _box_step(np.abs(truss_u - 0.5), 0.0, 0.14, 0.05)
    truss_diag = _box_step(np.abs((truss_u - (signed_r / (bw * 0.65) + 0.5)) % 1.0 - 0.5), 0.0, 0.11, 0.05)
    inner_truss = _box_step(dist_r, 0.0, bw * 0.34, aa) * np.clip(0.32 + 0.68 * np.maximum(truss_vert, truss_diag), 0.0, 1.0)

    # 2. Stepped, rectilinear Citadel Station Sector Hubs (Docking 126, Entertainment 081, Residential 082)
    hub_core = _box_step(sec_d, 0.0, 0.115, 0.008) * _box_step(signed_r, -bw * 1.18, bw * 1.08, aa)
    hub_tier = _box_step(sec_d, 0.0, 0.072, 0.007) * _box_step(signed_r, -bw * 1.55, bw * 1.38, aa)
    # Sharp ventral docking pylon / atmospheric tether spire jutting downward toward Telos IV
    ventral_pylon = _box_step(sec_d, 0.0, 0.026, 0.005) * _box_step(signed_r, -bw * 2.55, -bw * 1.15, aa)
    ventral_collar = _box_step(sec_d, 0.0, 0.044, 0.006) * _box_step(signed_r, -bw * 2.02, -bw * 1.78, aa)
    # Crisp dorsal comms/sensor tower masts at mid-span between hubs
    mid_d = np.abs(((ang_r / math.tau) * n_sec + 0.5) % 1.0 - 0.5)
    dorsal_block = _box_step(mid_d, 0.0, 0.052, 0.006) * _box_step(signed_r, bw * 0.68, bw * 1.32, aa)
    dorsal_spire = _box_step(mid_d, 0.0, 0.012, 0.004) * _box_step(signed_r, bw * 1.25, bw * 2.10, aa)

    solid_hull = np.clip(
        np.maximum.reduce([upper_beam, lower_beam, hub_core, hub_tier, ventral_pylon, ventral_collar, dorsal_block, dorsal_spire]),
        0.0,
        1.0,
    )
    hull_alpha = np.clip(np.maximum(solid_hull, inner_truss * 0.88), 0.0, 1.0)

    # High-contrast 3951 BBY weathered metallic durasteel panel shading
    panel_hi = _fbm_3d(dx * 52.0 + 2.3, dy * 52.0 - 1.1, dz * 52.0, 463, octaves=4)
    panel_grid = _box_step(np.abs(((ang_r / math.tau) * 280.0) % 1.0 - 0.5), 0.44, 0.50, 0.03)
    sun_lit = np.clip(dx * sun[0] + dy * sun[1] + dz * sun[2] + 0.35, 0.0, 1.0)

    # Distinct sunlit upper hull bevel vs recessed dark truss canyon vs cool cerulean Telos earthshine bounce!
    is_recess = (1.0 - solid_hull) * inner_truss
    upper_lit = _smoothstep(-bw * 0.25, bw * 0.78, signed_r)
    lower_bounce = _smoothstep(bw * 0.15, -bw * 1.35, signed_r)

    shadow_steel = np.array([0.08, 0.10, 0.14], dtype=np.float32)
    mid_steel = np.array([0.24, 0.28, 0.34], dtype=np.float32)
    lit_steel = np.array([0.58, 0.63, 0.70], dtype=np.float32)
    telos_bounce = np.array([0.16, 0.34, 0.48], dtype=np.float32)

    lit_f = np.clip(upper_lit * 0.62 + sun_lit * 0.34, 0.0, 1.0) * (0.78 + 0.30 * panel_hi) * (1.0 - 0.22 * panel_grid)
    hull_col = shadow_steel * (1.0 - lit_f[:, :, None]) + lit_steel * lit_f[:, :, None]
    # Darken recessed central truss canyon sharply for monumental architectural depth!
    hull_col = hull_col * (1.0 - is_recess[:, :, None] * 0.62) + mid_steel * (is_recess * 0.16)[:, :, None]
    # Warm-cool Telos IV underside earthshine bounce on ventral pylons & lower deck
    hull_col += telos_bounce * (lower_bounce * 0.34 * solid_hull)[:, :, None]
    # Crisp sunlit specular edge highlight along top deck rim
    top_rim = np.exp(-(((signed_r - bw * 0.70) / (bw * 0.07)) ** 2)) * (0.5 + 0.5 * sun_lit) * solid_hull
    hull_col += np.array([0.36, 0.42, 0.48], dtype=np.float32) * (top_rim * 0.48)[:, :, None]

    img = img * (1.0 - hull_alpha[:, :, None]) + hull_col * hull_alpha[:, :, None]

    # Crisp pinpoint station viewport rows, cyan docking bay airlocks & amber pylon beacons (bloom-safe <= 0.70!)
    win_row = _box_step(np.abs(signed_r - bw * 0.50), 0.0, bw * 0.06, aa * 0.6)
    win_row2 = _box_step(np.abs(signed_r + bw * 0.50), 0.0, bw * 0.055, aa * 0.6)
    win_dots = (np.clip(np.cos(ang_r * 220.0), 0.0, 1.0) ** 18.0) * _smoothstep(0.35, 0.65, panel_hi)
    amber_wins = (win_row + win_row2 * 0.75) * win_dots * solid_hull

    dock_bay = _box_step(sec_d, 0.0, 0.042, 0.005) * _box_step(signed_r, -bw * 0.22, bw * 0.22, aa * 0.8)
    bay_cyan = dock_bay * (0.55 + 0.45 * (np.clip(np.cos(ang_r * 140.0), 0.0, 1.0) ** 6.0))
    pylon_tip = _box_step(sec_d, 0.0, 0.015, 0.004) * _box_step(signed_r, -bw * 2.52, -bw * 2.34, aa * 0.7)

    img += np.array([0.70, 0.54, 0.28], dtype=np.float32) * (amber_wins * 0.68)[:, :, None]
    img += np.array([0.20, 0.64, 0.72], dtype=np.float32) * (bay_cyan * 0.64)[:, :, None]
    img += np.array([0.70, 0.32, 0.16], dtype=np.float32) * (pylon_tip * 0.64)[:, :, None]
    return img


def _render_telos_iv_horizon(
    img: np.ndarray,
    dx: np.ndarray,
    dy: np.ndarray,
    dz: np.ndarray,
    sun: np.ndarray,
) -> np.ndarray:
    """
    Mid-orbit curved Telos IV hemisphere rising across the lower cockpit canopy (+Y):
      - Crisp multi-scale geology: scarred rust-ochre/obsidian Chaos Wastes (west/port)
        sharply divided from emerald Ithorian Restoration Zones & turquoise coastal sea
        (east/starboard) by razor-sharp luminous turquoise Restoration Shield boundary arcs!
      - High-frequency fractal coastlines, crisp swirling cyclone cloud fronts, polar ice edge.
      - Radiant pale-blue Rayleigh atmospheric scattering limb fading cleanly into orbital black.
    """
    c_az = math.radians(90.0)   # +Y = cockpit forward!
    c_el = math.radians(-50.0)
    center = np.array([
        math.cos(c_el) * math.cos(c_az),
        math.cos(c_el) * math.sin(c_az),
        math.sin(c_el),
    ], dtype=np.float32)
    ang_r = math.radians(56.0)
    sin_r = math.sin(ang_r)

    d_orb = 1.0 / sin_r
    p_dot = dx * center[0] + dy * center[1] + dz * center[2]
    disc = (p_dot * p_dot - (1.0 - sin_r * sin_r)) * (d_orb * d_orb)
    hit = (p_dot > 0.0) & (disc > 0.0)

    # Radiant pale-blue atmospheric Rayleigh limb curving cleanly above the solid planetary horizon!
    ang_from_center = np.arccos(np.clip(p_dot, -1.0, 1.0))
    limb_above = np.maximum(ang_from_center - ang_r, 0.0)
    sun_side = np.clip(dx * sun[0] + dy * sun[1] + dz * sun[2] + 0.62, 0.22, 1.0)
    atmo_wide = np.exp(-((limb_above / math.radians(6.2)) ** 1.35)) * 0.44
    atmo_tight = np.exp(-((limb_above / math.radians(1.45)) ** 1.55)) * 0.58
    atmo_outer = (atmo_wide + atmo_tight) * (ang_from_center >= ang_r - 0.002).astype(np.float32) * sun_side
    atmo_col = np.array([0.34, 0.68, 0.94], dtype=np.float32)
    img = img + atmo_col * (atmo_outer * 0.66)[:, :, None]

    if not np.any(hit):
        return img

    t_hit = d_orb * p_dot[hit] - np.sqrt(np.maximum(disc[hit], 0.0))
    hx = dx[hit] * t_hit - d_orb * center[0]
    hy = dy[hit] * t_hit - d_orb * center[1]
    hz = dz[hit] * t_hit - d_orb * center[2]
    hlen = np.sqrt(hx * hx + hy * hy + hz * hz) + 1e-8
    nx, ny, nz = hx / hlen, hy / hlen, hz / hlen

    p_east = _norm((1.0, 0.0, 0.0))
    p_north = np.cross(p_east, center)
    p_north = p_north / (np.linalg.norm(p_north) + 1e-8)
    lx = nx * p_east[0] + ny * p_east[1] + nz * p_east[2]
    ly = nx * p_north[0] + ny * p_north[1] + nz * p_north[2]
    lz = -(nx * center[0] + ny * center[1] + nz * center[2])

    cos_view = np.clip(-(nx * dx[hit] + ny * dy[hit] + nz * dz[hit]), 0.0, 1.0)
    ndotl = nx * sun[0] + ny * sun[1] + nz * sun[2]
    day_lit = _smoothstep(-0.16, 0.34, ndotl)
    diffuse_shade = 0.26 + 0.74 * np.clip(ndotl * 0.85 + 0.24, 0.0, 1.0)

    # High-frequency crisp NASA-grade orbital fractal geology (3 spatial scales -> razor sharp!)
    cont_lo = _fbm_3d(lx * 4.5 + 0.7, ly * 4.5 - 0.4, lz * 4.5 + 1.2, 501, octaves=5)
    cont_mid = _fbm_3d(lx * 16.0 - 1.5, ly * 16.0 + 2.1, lz * 16.0, 509, octaves=4)
    cont_hi = _fbm_3d(lx * 44.0 + 0.8, ly * 44.0 - 2.3, lz * 44.0 + 1.4, 513, octaves=3)
    cont = cont_lo * 0.54 + cont_mid * 0.30 + cont_hi * 0.16

    scars_lo = _ridged_3d(lx * 12.0 - 1.2, ly * 12.0 + 0.8, lz * 12.0, 521, octaves=5)
    scars_hi = _ridged_3d(lx * 38.0 + 0.5, ly * 38.0 - 1.9, lz * 38.0, 523, octaves=4)
    scars = scars_lo * 0.58 + scars_hi * 0.42

    # -------------------------------------------------------------------------
    # RAZOR-SHARP LUMINOUS TURQUOISE RESTORATION SHIELD BOUNDARY ARCS
    # Clean architectural perimeter arcs with tiny glowing pylon nodes dividing
    # scarred ochre/rust Chaos Wastes (west) from emerald Restoration Zones (east)!
    # -------------------------------------------------------------------------
    warp_s = (_fbm_3d(lx * 3.2 + 1.0, ly * 3.2, lz * 3.2, 541, octaves=3) - 0.5) * 0.12
    shield_coord_1 = (lx + 0.04) - 0.24 * (ly - 0.25) + warp_s
    shield_coord_2 = np.hypot((lx - 0.38) * 1.15, (ly - 0.44) * 1.35) - 0.32 + warp_s * 0.45

    in_rest_zone = _smoothstep(-0.012, 0.015, shield_coord_1) * _smoothstep(0.14, -0.012, shield_coord_2 - 0.16)
    in_rest_zone = np.maximum(in_rest_zone, _smoothstep(0.015, -0.012, shield_coord_2))

    # Razor-thin luminous barrier core (sigma ~ 0.0032 -> crisp laser-like orbital containment line!)
    vis_arc1 = _smoothstep(-0.32, 0.08, ly)
    core_1 = np.exp(-((shield_coord_1 / 0.0034) ** 2)) * vis_arc1
    core_2 = np.exp(-((shield_coord_2 / 0.0032) ** 2))
    # Subtle stepped shield pylon beacon nodes along the perimeter lines
    nodes_1 = np.exp(-((shield_coord_1 / 0.0068) ** 2)) * (np.clip(np.cos(ly * 72.0), 0.0, 1.0) ** 24.0) * vis_arc1
    nodes_2 = np.exp(-((shield_coord_2 / 0.0062) ** 2)) * (np.clip(np.cos(np.arctan2(ly - 0.44, lx - 0.38) * 24.0), 0.0, 1.0) ** 24.0)
    shield_core = np.clip(core_1 + core_2 * 0.90 + (nodes_1 + nodes_2) * 0.55, 0.0, 1.0)
    # Delicate narrow atmospheric curtain shimmer hugging the boundary
    shield_halo = np.clip(
        np.exp(-((shield_coord_1 / 0.018) ** 2)) * 0.28 * vis_arc1
        + np.exp(-((shield_coord_2 / 0.016) ** 2)) * 0.25,
        0.0,
        0.34,
    )

    # 1) Scarred Ochre / Rust-Red / Charred-Obsidian Chaos Wastes (west flank!)
    waste_rust = np.array([0.56, 0.24, 0.13], dtype=np.float32)
    waste_ochre = np.array([0.68, 0.44, 0.21], dtype=np.float32)
    waste_obsidian = np.array([0.16, 0.12, 0.11], dtype=np.float32)
    scar_m = _smoothstep(0.42, 0.72, scars)[:, None]
    ash_m = _smoothstep(0.54, 0.74, cont_lo * 0.7 + scars_hi * 0.3)[:, None]
    waste_col = waste_rust * (1.0 - scar_m) + waste_ochre * scar_m
    waste_col = waste_col * (1.0 - ash_m * 0.65) + waste_obsidian * (ash_m * 0.65)
    waste_col *= (0.72 + 0.52 * scars_hi)[:, None]

    # 2) Emerald Ithorian Restoration Zones & Turquoise Coastal Sea (east flank!)
    ocean_deep = np.array([0.03, 0.16, 0.36], dtype=np.float32)
    ocean_mid = np.array([0.06, 0.32, 0.48], dtype=np.float32)
    ocean_shal = np.array([0.12, 0.54, 0.60], dtype=np.float32)
    mid_m = _smoothstep(0.35, 0.45, cont)[:, None]
    shal_m = _smoothstep(0.44, 0.49, cont)[:, None]
    ocean_col = ocean_deep * (1.0 - mid_m) + ocean_mid * mid_m
    ocean_col = ocean_col * (1.0 - shal_m) + ocean_shal * shal_m
    glint = (np.maximum(ndotl, 0.0) ** 3.2) * (cos_view ** 1.3) * (1.0 - _smoothstep(0.47, 0.51, cont))
    ocean_col += np.array([0.24, 0.40, 0.48], dtype=np.float32) * (glint * 0.56)[:, None]

    # Crisp fractal coastline transition!
    land_t = _smoothstep(0.485, 0.504, cont)[:, None]
    rest_emerald = np.array([0.12, 0.46, 0.25], dtype=np.float32)
    rest_meadow = np.array([0.34, 0.58, 0.24], dtype=np.float32)
    flora_t = _smoothstep(0.38, 0.68, cont_mid * 0.6 + cont_hi * 0.4)[:, None]
    green_col = rest_emerald * (1.0 - flora_t) + rest_meadow * flora_t
    green_col *= (0.74 + 0.48 * scars_hi)[:, None]
    rest_col = ocean_col * (1.0 - land_t) + green_col * land_t

    surf = waste_col * (1.0 - in_rest_zone[:, None]) + rest_col * in_rest_zone[:, None]

    # Crisp glacial northern Polar Plateau cap near upper planetary horizon (ly > 0.64)
    polar_m = _smoothstep(0.64, 0.78, ly + (cont_mid - 0.5) * 0.14)[:, None]
    surf = surf * (1.0 - polar_m * 0.80) + np.array([0.76, 0.84, 0.90], dtype=np.float32) * (polar_m * 0.80)

    # Crisp multi-scale swirling cyclonic cloud bands + offset ground shadow (ZERO blurry blobs!)
    wx = (_fbm_3d(lx * 7.5 + 1.4, ly * 7.5, lz * 7.5, 563, octaves=3) - 0.5) * 0.24
    wy = (_fbm_3d(lx * 7.5, ly * 7.5 + 2.1, lz * 7.5, 569, octaves=3) - 0.5) * 0.24
    qx, qy = lx + wx, ly + wy
    cl_lo = _fbm_3d(qx * 11.0, qy * 6.8, lz * 11.0, 577, octaves=5)
    cl_hi = _ridged_3d(qx * 32.0 - 1.3, qy * 20.0 + 0.9, lz * 32.0, 587, octaves=4)
    cl_d = cl_lo * 0.62 + cl_hi * 0.38
    cl_sh = _fbm_3d((qx + 0.012) * 11.0, (qy - 0.008) * 6.8, lz * 11.0, 577, octaves=4)
    surf *= (1.0 - np.clip((cl_sh - 0.54) * 3.4, 0.0, 0.50))[:, None]

    c_alpha = np.clip((cl_d - 0.57) * 5.8, 0.0, 0.84)[:, None]
    c_alpha = c_alpha * c_alpha * (3.0 - 2.0 * c_alpha)
    c_waste = np.array([0.76, 0.64, 0.54], dtype=np.float32)
    c_clean = np.array([0.88, 0.93, 0.98], dtype=np.float32)
    c_col = c_waste * (1.0 - in_rest_zone[:, None]) + c_clean * in_rest_zone[:, None]
    surf = surf * (1.0 - c_alpha) + c_col * c_alpha

    lit_surf = surf * diffuse_shade[:, None]

    # Pale-blue atmospheric Rayleigh scatter intensifying cleanly toward the curved planetary limb
    limb_f = ((1.0 - cos_view) ** 2.15 * 0.78 * (0.36 + 0.64 * day_lit))[:, None]
    lit_surf = lit_surf * (1.0 - limb_f) + np.array([0.30, 0.68, 0.94], dtype=np.float32) * limb_f

    # Crisp luminous turquoise Restoration Shield barrier lines & delicate halo
    shield_col = np.array([0.16, 0.76, 0.74], dtype=np.float32)
    halo_col = np.array([0.10, 0.54, 0.62], dtype=np.float32)
    lit_surf = lit_surf + shield_col * (shield_core * 0.72)[:, None] + halo_col * (shield_halo * 0.42)[:, None]

    edge_aa = _smoothstep(0.0, 0.042, cos_view)[:, None]
    img[hit] = img[hit] * (1.0 - edge_aa) + lit_surf * edge_aa
    return img


def generate_telos_ascent_sky_texture(out_png: Path) -> np.ndarray:
    """Synthesizes seamless 1024x1024 POT Telos IV Mid-Orbit Ascent sky texture and saves PNG."""
    dx, dy, dz, _, _ = _make_sphere_dir_grid(SKY_W, SKY_H)
    sun = _norm((0.731, 0.493, 0.469))

    img = _render_stars_and_nebula(dx, dy, dz)

    # Crisp orbital Telos-system sun disc + tight optical corona + subtle 4-point diffraction flare
    s_dot = np.clip(dx * sun[0] + dy * sun[1] + dz * sun[2], -1.0, 1.0)
    s_ang = np.degrees(np.arccos(s_dot))
    sun_halo = np.exp(-((s_ang / 8.5) ** 1.4)) * 0.14 + np.exp(-((s_ang / 2.0) ** 1.8)) * 0.30
    sun_disc = _smoothstep(1.15, 0.42, s_ang) * 0.66
    s_r = np.cross(np.array([0.0, 0.0, 1.0], dtype=np.float32), sun)
    s_r /= np.linalg.norm(s_r) + 1e-8
    s_u = np.cross(sun, s_r)
    sx_p = dx * s_r[0] + dy * s_r[1] + dz * s_r[2]
    sy_p = dx * s_u[0] + dy * s_u[1] + dz * s_u[2]
    spikes = (
        (s_dot > 0.85).astype(np.float32)
        * (
            np.exp(-((sy_p / 0.0028) ** 2)) * np.exp(-((sx_p / 0.060) ** 2))
            + np.exp(-((sx_p / 0.0028) ** 2)) * np.exp(-((sy_p / 0.045) ** 2))
        )
        * 0.24
    )
    img += np.array([0.50, 0.72, 0.94], dtype=np.float32) * (sun_halo + spikes)[:, :, None]
    img += np.array([0.84, 0.80, 0.72], dtype=np.float32) * sun_disc[:, :, None]

    # Render Citadel Station orbital ring first, then Telos IV below so planet naturally occludes back arc!
    img = _render_citadel_orbital_ring(img, dx, dy, dz, sun)
    img = _render_telos_iv_horizon(img, dx, dy, dz, sun)

    # Chromaticity-preserving bloom-safe tone ceiling strictly <= 204/255 (~0.80)!
    max_c = np.maximum(np.max(img, axis=-1, keepdims=True), 1e-6)
    cap = BLOOM_SAFE_CAP_U8 / 255.0
    scale = np.where(max_c > cap, cap / max_c, 1.0)
    img = np.clip(img * scale, 0.0, cap)

    rgb_u8 = np.clip(np.rint(img * 255.0), 0, BLOOM_SAFE_CAP_U8).astype(np.uint8)
    save_png(out_png, rgb_u8)

    seam_diff = float(np.mean(np.abs(rgb_u8[:, 0].astype(np.float32) - rgb_u8[:, -1].astype(np.float32))))
    print(
        f"  [SKY] wrote {out_png.name} ({SKY_W}x{SKY_H} POT) | "
        f"max_rgb={int(rgb_u8.max())}/255 | wrap_seam_mae={seam_diff:.2f}"
    )
    return rgb_u8


def render_sky_cockpit_preview(rgb_u8: np.ndarray, preview_path: Path) -> None:
    """
    Renders a crisp 6-panel 3D cockpit-viewport perspective & full-panorama QA contact sheet
    directly from `pr_tel_ascent_sky.png` (pure NumPy, zero PIL dependency inside Blender).
    Panels:
      Row 1: [Port-Forward Window NW (+128 deg)] [Main Cockpit Canopy (+Y / +90 deg)] [Starboard-Forward NE (+52 deg)]
      Row 2: [Upper Canopy: Citadel Station Ring (+Y, +22 deg)] [Lower Canopy: Telos IV Shield Divide (+Y, -14 deg)] [Full 1024x1024 Equirectangular]
    """
    src = rgb_u8.astype(np.float32) / 255.0
    sh, sw, _ = src.shape

    def sample_view(az_deg: float, el_deg: float, fov_h_deg: float = 68.0, pw: int = 512, ph: int = 340) -> np.ndarray:
        az = math.radians(az_deg)
        el = math.radians(el_deg)
        fwd = _norm((math.cos(el) * math.cos(az), math.cos(el) * math.sin(az), math.sin(el)))
        world_up = np.array([0.0, 0.0, 1.0], dtype=np.float32)
        right = np.cross(fwd, world_up)
        right /= np.linalg.norm(right) + 1e-8
        up = np.cross(right, fwd)

        aspect = pw / float(ph)
        th = math.tan(math.radians(fov_h_deg * 0.5))
        tv = th / aspect
        xs = np.linspace(-th, th, pw, dtype=np.float32)[None, :]
        ys = np.linspace(tv, -tv, ph, dtype=np.float32)[:, None]

        vx = fwd[0] + right[0] * xs + up[0] * ys
        vy = fwd[1] + right[1] * xs + up[1] * ys
        vz = fwd[2] + right[2] * xs + up[2] * ys
        vl = np.sqrt(vx * vx + vy * vy + vz * vz) + 1e-8
        vx /= vl
        vy /= vl
        vz /= vl

        v_phi = np.mod(np.arctan2(vy, vx), math.tau)
        u = np.mod(1.0 - v_phi / math.tau, 1.0)
        v = np.clip((90.0 - np.degrees(np.arcsin(np.clip(vz, -1.0, 1.0)))) / 180.0, 0.0, 0.9999)

        fx = u * sw - 0.5
        fy = v * sh - 0.5
        x0 = np.floor(fx).astype(np.int32) % sw
        x1 = (x0 + 1) % sw
        y0 = np.clip(np.floor(fy).astype(np.int32), 0, sh - 1)
        y1 = np.clip(y0 + 1, 0, sh - 1)
        wx = (fx - np.floor(fx))[:, :, None]
        wy = (fy - np.floor(fy))[:, :, None]

        c00 = src[y0, x0]
        c10 = src[y0, x1]
        c01 = src[y1, x0]
        c11 = src[y1, x1]
        out = (c00 * (1.0 - wx) + c10 * wx) * (1.0 - wy) + (c01 * (1.0 - wx) + c11 * wx) * wy
        return np.clip(np.rint(out * 255.0), 0, 255).astype(np.uint8)

    pw, ph = 512, 340
    p1 = sample_view(128.0, 4.0, 68.0, pw, ph)
    p2 = sample_view(90.0, 4.0, 74.0, pw, ph)
    p3 = sample_view(52.0, 4.0, 68.0, pw, ph)
    p4 = sample_view(90.0, 22.0, 62.0, pw, ph)
    p5 = sample_view(90.0, -14.0, 64.0, pw, ph)

    iy = np.clip(np.floor(np.linspace(0, sh - 1, ph)).astype(np.int32), 0, sh - 1)
    ix = np.clip(np.floor(np.linspace(0, sw - 1, pw)).astype(np.int32), 0, sw - 1)
    p6 = rgb_u8[iy[:, None], ix[None, :]]

    gap = 12
    sheet_w = pw * 3 + gap * 4
    sheet_h = ph * 2 + gap * 3
    sheet = np.full((sheet_h, sheet_w, 3), 18, dtype=np.uint8)
    panels = [(p1, 0, 0), (p2, 1, 0), (p3, 2, 0), (p4, 0, 1), (p5, 1, 1), (p6, 2, 1)]
    for pan, col, row in panels:
        x0 = gap + col * (pw + gap)
        y0 = gap + row * (ph + gap)
        sheet[y0 : y0 + ph, x0 : x0 + pw] = pan
        sheet[y0 : y0 + 2, x0 : x0 + pw] = (38, 86, 104)
        sheet[y0 + ph - 2 : y0 + ph, x0 : x0 + pw] = (38, 86, 104)
        sheet[y0 : y0 + ph, x0 : x0 + 2] = (38, 86, 104)
        sheet[y0 : y0 + ph, x0 + pw - 2 : x0 + pw] = (38, 86, 104)

    save_png(preview_path, sheet)
    print(f"  [SKY-QA] wrote 6-panel cockpit viewport preview -> {preview_path}")


# ==============================================================================
# 2. INWARD-FACING MID-ORBIT TELOS IV SKY DOME GLB (`pr_tel_ascent_sky.glb`)
# ==============================================================================

def build_pr_tel_ascent_sky(sky_rgb_u8: np.ndarray, tmp_dir: Path) -> list[bpy.types.Object]:
    """
    Builds the inward-facing panoramic 90.0 m radius mid-orbit Telos IV sky dome GLB:
      - Zero degenerate triangles (polar rings stop at +/-88.5 deg, closed with clean pole caps).
      - Exact analytical smooth sphere normals (-pos.normalized()) across the u=0/1 seam (ZERO crease!).
      - Strictly positive 2D UV winding area (0.0% inverted UVs!).
      - Full PBR textures (1024x1024 POT albedo + bloom-safe emissive <= 0.72 + POT ORM + Normal),
        doubleSided=True so both interior cockpit view and exterior meshscope audit show 0 red backfaces!
    """
    radius = 90.0
    slices = 64
    rings = 32
    max_elev_deg = 88.5
    min_elev_deg = -88.5

    bm = bmesh.new()
    uv_layer = bm.loops.layers.uv.verify()

    v_grid: list[list[bmesh.types.BMVert]] = []
    uv_grid: list[list[tuple[float, float]]] = []
    for r in range(rings + 1):
        frac = r / float(rings)
        elev_deg = max_elev_deg * (1.0 - frac) + min_elev_deg * frac
        elev = math.radians(elev_deg)
        cos_e = math.cos(elev)
        sin_e = math.sin(elev)
        v_bl = (elev_deg + 90.0) / 180.0
        row_v = []
        row_uv = []
        for s in range(slices + 1):
            u = s / float(slices)
            phi = (1.0 - u) * math.tau
            x = radius * cos_e * math.cos(phi)
            y = radius * cos_e * math.sin(phi)
            z = radius * sin_e
            row_v.append(bm.verts.new(Vector((x, y, z))))
            row_uv.append((u, v_bl))
        v_grid.append(row_v)
        uv_grid.append(row_uv)

    for r in range(rings):
        for s in range(slices):
            a = v_grid[r][s]
            b = v_grid[r + 1][s]
            c = v_grid[r + 1][s + 1]
            d = v_grid[r][s + 1]
            uva, uvb, uvc, uvd = uv_grid[r][s], uv_grid[r + 1][s], uv_grid[r + 1][s + 1], uv_grid[r][s + 1]
            f1 = bm.faces.new((a, b, c))
            for lp, uv in zip(f1.loops, (uva, uvb, uvc)):
                lp[uv_layer].uv = uv
            f2 = bm.faces.new((a, c, d))
            for lp, uv in zip(f2.loops, (uva, uvc, uvd)):
                lp[uv_layer].uv = uv

    v_top = bm.verts.new(Vector((0.0, 0.0, radius)))
    for s in range(slices):
        u_mid = (s + 0.5) / float(slices)
        f = bm.faces.new((v_top, v_grid[0][s], v_grid[0][s + 1]))
        for lp, uv in zip(f.loops, ((u_mid, 1.0), uv_grid[0][s], uv_grid[0][s + 1])):
            lp[uv_layer].uv = uv

    v_bot = bm.verts.new(Vector((0.0, 0.0, -radius)))
    for s in range(slices):
        u_mid = (s + 0.5) / float(slices)
        f = bm.faces.new((v_grid[-1][s], v_bot, v_grid[-1][s + 1]))
        for lp, uv in zip(f.loops, (uv_grid[-1][s], (u_mid, 0.0), uv_grid[-1][s + 1])):
            lp[uv_layer].uv = uv

    albedo_rgba = np.concatenate(
        [sky_rgb_u8, np.full((SKY_H, SKY_W, 1), 255, dtype=np.uint8)],
        axis=-1,
    )
    orm_sky = np.zeros((256, 256, 4), dtype=np.uint8)
    orm_sky[:, :, 0] = 255
    orm_sky[:, :, 1] = 245
    orm_sky[:, :, 2] = 0
    orm_sky[:, :, 3] = 255
    norm_sky = np.zeros((256, 256, 3), dtype=np.uint8)
    norm_sky[:, :, 0] = 128
    norm_sky[:, :, 1] = 128
    norm_sky[:, :, 2] = 255

    sky_mat = make_pbr_mat(
        "pr_tel_ascent_sky_mat",
        tmp_dir,
        albedo=albedo_rgba,
        normal=norm_sky,
        orm=orm_sky,
        emissive=sky_rgb_u8,
        emissive_strength=0.72,
        metallic=0.0,
        roughness=0.96,
        alpha_mode="OPAQUE",
        double_sided=True,
    )

    obj = make_mesh_obj("pr_tel_ascent_sky_dome", bm, sky_mat, smooth=True, recalc=False)
    if obj is not None:
        # Lock exact analytical inward sphere normals (-pos.normalized()) so the u=0/1 seam is 100% invisible!
        mesh = obj.data
        verts = mesh.vertices
        custom_norms = []
        for loop in mesh.loops:
            vco = verts[loop.vertex_index].co
            n = (-vco).normalized()
            custom_norms.append((n.x, n.y, n.z))
        mesh.normals_split_custom_set(custom_norms)
        mesh.update()
        return [obj]
    return []


# ==============================================================================
# 3. 3951 BBY EBON HAWK COCKPIT COMM HOLO-PROJECTOR (`pr_ebo_holo_proj.glb`)
# ==============================================================================

class EboHoloMaterialCache(StarWarsMaterialCache):
    """Bespoke 3951 BBY weathered Corellian durasteel, copper, canon Aurebesh screen & cyan emitter PBR."""

    def __init__(self, tmp_dir: Path):
        super().__init__(tmp_dir)
        self._build_holo_specs()

    def _build_holo_specs(self) -> None:
        S = 512
        yy, xx = np.mgrid[0:S, 0:S].astype(np.float32) / float(S)

        # 1. Weathered 3951 BBY Ebon Hawk Olive-Slate Painted Corellian Durasteel
        # Offset panel seams off x=0.5 so vertical seams frame edges cleanly instead of bisecting front faces!
        n_pat = fbm(S, S, 911, octaves=5)
        n_chip = fbm(S, S, 919, octaves=4)
        br = brushed_noise(S, S, 929, horiz=True)
        seam_x = (np.abs(((xx + 0.25) * 2.0) % 1.0 - 0.5) > 0.488).astype(np.float32)
        seam_y = (np.abs(((yy + 0.12) * 3.0) % 1.0 - 0.5) > 0.486).astype(np.float32)
        seam = np.maximum(seam_x, seam_y)
        edge_band = np.clip(
            np.exp(-((np.abs(((xx + 0.25) * 2.0) % 1.0 - 0.5) - 0.46) / 0.032) ** 2)
            + np.exp(-((np.abs(((yy + 0.12) * 3.0) % 1.0 - 0.5) - 0.46) / 0.032) ** 2),
            0.0,
            1.0,
        )
        chip_m = _smoothstep(0.52, 0.74, n_chip * (0.42 + 0.85 * edge_band)) * (1.0 - seam)
        drip = np.clip((n_pat - 0.44) * 1.8, 0.0, 1.0) * np.exp(-((((yy + 0.12) * 3.0) % 1.0) / 0.22) ** 2) * 0.30

        h_olive = 0.52 + 0.06 * br + 0.05 * n_pat - 0.22 * seam - 0.04 * chip_m
        alb_o = np.zeros((S, S, 4), dtype=np.float32)
        mod_o = np.clip(0.86 + 0.24 * n_pat + 0.08 * (br - 0.5) - 0.34 * seam - 0.24 * drip, 0.20, 1.15)
        p_r = np.clip(0.25 * mod_o, 0.05, 0.55)
        p_g = np.clip(0.29 * mod_o, 0.06, 0.60)
        p_b = np.clip(0.28 * mod_o, 0.06, 0.58)
        st_v = np.clip(0.47 + 0.12 * br, 0.24, 0.66)
        alb_o[:, :, 0] = p_r * (1.0 - chip_m) + st_v * 0.96 * chip_m
        alb_o[:, :, 1] = p_g * (1.0 - chip_m) + st_v * 1.00 * chip_m
        alb_o[:, :, 2] = p_b * (1.0 - chip_m) + st_v * 1.05 * chip_m
        alb_o[:, :, 3] = 1.0
        orm_o = np.zeros((S, S, 4), dtype=np.float32)
        orm_o[:, :, 0] = np.clip(0.96 - 0.36 * seam - 0.12 * drip, 0.44, 1.0)
        orm_o[:, :, 1] = np.clip(0.55 + 0.14 * n_pat + 0.16 * seam - 0.22 * chip_m, 0.26, 0.84)
        orm_o[:, :, 2] = np.clip(0.32 + 0.52 * chip_m - 0.16 * seam, 0.12, 0.88)
        orm_o[:, :, 3] = 1.0
        self._specs["ebo_holo_olive"] = dict(
            albedo=np.clip(alb_o * 255, 0, 255).astype(np.uint8),
            normal=height_to_normal(h_olive, strength=2.6),
            orm=np.clip(orm_o * 255, 0, 255).astype(np.uint8),
        )

        # 2. Dark Forged Corellian Gunmetal
        alb_g = np.zeros((S, S, 4), dtype=np.float32)
        gv = np.clip(0.17 + 0.06 * br - 0.04 * n_pat - 0.08 * seam, 0.06, 0.34)
        alb_g[:, :, 0] = gv * 0.94
        alb_g[:, :, 1] = gv * 1.00
        alb_g[:, :, 2] = gv * 1.08
        alb_g[:, :, 3] = 1.0
        orm_g = np.zeros((S, S, 4), dtype=np.float32)
        orm_g[:, :, 0] = np.clip(0.94 - 0.28 * seam, 0.46, 1.0)
        orm_g[:, :, 1] = np.clip(0.42 + 0.14 * n_pat + 0.12 * seam, 0.28, 0.72)
        orm_g[:, :, 2] = np.clip(0.76 - 0.14 * seam, 0.44, 0.88)
        orm_g[:, :, 3] = 1.0
        self._specs["ebo_holo_gunmetal"] = dict(
            albedo=np.clip(alb_g * 255, 0, 255).astype(np.uint8),
            normal=height_to_normal(0.5 + 0.06 * br - 0.18 * seam, strength=2.5),
            orm=np.clip(orm_g * 255, 0, 255).astype(np.uint8),
        )

        # 3. Brushed Machined Corellian Durasteel
        alb_s = np.zeros((S, S, 4), dtype=np.float32)
        sv = np.clip(0.45 + 0.12 * br - 0.08 * n_pat - 0.16 * seam, 0.18, 0.68)
        alb_s[:, :, 0] = sv * 0.96
        alb_s[:, :, 1] = sv * 1.00
        alb_s[:, :, 2] = sv * 1.06
        alb_s[:, :, 3] = 1.0
        orm_s = np.zeros((S, S, 4), dtype=np.float32)
        orm_s[:, :, 0] = np.clip(0.95 - 0.30 * seam, 0.48, 1.0)
        orm_s[:, :, 1] = np.clip(0.32 + 0.14 * n_pat + 0.14 * seam, 0.22, 0.66)
        orm_s[:, :, 2] = np.clip(0.86 - 0.18 * seam, 0.48, 0.94)
        orm_s[:, :, 3] = 1.0
        self._specs["ebo_holo_steel"] = dict(
            albedo=np.clip(alb_s * 255, 0, 255).astype(np.uint8),
            normal=height_to_normal(0.5 + 0.08 * br - 0.18 * seam, strength=2.4),
            orm=np.clip(orm_s * 255, 0, 255).astype(np.uint8),
        )

        # 4. Weathered Copper / Burnished Brass Couplings & Focusing Vanes
        alb_c = np.zeros((S, S, 4), dtype=np.float32)
        cv = np.clip(0.82 + 0.18 * br - 0.16 * n_pat, 0.46, 1.06)
        verd = _smoothstep(0.68, 0.86, n_pat) * 0.26
        alb_c[:, :, 0] = np.clip(0.64 * cv * (1.0 - verd) + 0.18 * verd, 0.14, 0.76)
        alb_c[:, :, 1] = np.clip(0.41 * cv * (1.0 - verd) + 0.38 * verd, 0.12, 0.58)
        alb_c[:, :, 2] = np.clip(0.24 * cv * (1.0 - verd) + 0.32 * verd, 0.08, 0.44)
        alb_c[:, :, 3] = 1.0
        orm_c = np.zeros((S, S, 4), dtype=np.float32)
        orm_c[:, :, 0] = np.clip(0.94 - 0.16 * n_pat, 0.62, 1.0)
        orm_c[:, :, 1] = np.clip(0.34 + 0.16 * n_pat + 0.22 * verd, 0.24, 0.68)
        orm_c[:, :, 2] = np.clip(0.86 - 0.34 * verd, 0.42, 0.92)
        orm_c[:, :, 3] = 1.0
        self._specs["ebo_holo_copper"] = dict(
            albedo=np.clip(alb_c * 255, 0, 255).astype(np.uint8),
            normal=height_to_normal(0.5 + 0.07 * br + 0.05 * n_pat, strength=2.2),
            orm=np.clip(orm_c * 255, 0, 255).astype(np.uint8),
        )

        # 5. Front Pedestal Aurebesh Hull Stencil Plate (STRICTLY Canon Aurebesh ONLY -- ZERO English!)
        alb_st = alb_o.copy()
        aur_top = render_aurebesh_text(S, S, "COMM", 0.14, 0.86, 0.58, 0.80, stroke=0.0115)
        aur_sub = render_aurebesh_text(S, S, "LINK", 0.20, 0.80, 0.30, 0.48, stroke=0.0095)
        scuff = _smoothstep(0.24, 0.72, n_chip)
        stencil_m = np.clip((aur_top + aur_sub) * (0.66 + 0.34 * scuff), 0.0, 1.0)
        band_m = ((yy > 0.80) & (yy < 0.89) & (xx > 0.08) & (xx < 0.92)).astype(np.float32) * (0.70 + 0.30 * scuff)
        rivet = np.zeros((S, S), dtype=np.float32)
        for rx, ry in ((0.09, 0.10), (0.91, 0.10), (0.09, 0.90), (0.91, 0.90)):
            rivet = np.maximum(rivet, np.exp(-(((xx - rx) ** 2 + (yy - ry) ** 2) / (0.022 ** 2))))
        alb_st[:, :, 0] = alb_st[:, :, 0] * (1.0 - band_m * 0.75) + 0.58 * (band_m * 0.75)
        alb_st[:, :, 1] = alb_st[:, :, 1] * (1.0 - band_m * 0.75) + 0.39 * (band_m * 0.75)
        alb_st[:, :, 2] = alb_st[:, :, 2] * (1.0 - band_m * 0.75) + 0.16 * (band_m * 0.75)
        alb_st[:, :, 0] = alb_st[:, :, 0] * (1.0 - stencil_m * 0.86) + 0.76 * (stencil_m * 0.86)
        alb_st[:, :, 1] = alb_st[:, :, 1] * (1.0 - stencil_m * 0.86) + 0.74 * (stencil_m * 0.86)
        alb_st[:, :, 2] = alb_st[:, :, 2] * (1.0 - stencil_m * 0.86) + 0.66 * (stencil_m * 0.86)
        alb_st[:, :, :3] = np.clip(alb_st[:, :, :3] + rivet[:, :, None] * 0.14, 0.0, 0.82)
        self._specs["ebo_holo_stencil"] = dict(
            albedo=np.clip(alb_st * 255, 0, 255).astype(np.uint8),
            normal=height_to_normal(h_olive + rivet * 0.18 + stencil_m * 0.02, strength=2.6),
            orm=np.clip(orm_o * 255, 0, 255).astype(np.uint8),
        )

        # 6. Recessed Sloped Canon Aurebesh Comm Telemetry Screen (bloom-safe <= 0.70, ZERO English!)
        scr = np.zeros((S, S, 3), dtype=np.float32)
        scr[:, :, 0] = 0.018
        scr[:, :, 1] = 0.068
        scr[:, :, 2] = 0.095
        scan = 0.88 + 0.12 * np.sin(yy * S * 0.90)
        vig = np.clip(1.0 - 0.44 * ((xx - 0.5) ** 2 + (yy - 0.5) ** 2) * 2.1, 0.42, 1.0)
        cx_p, cy_p = 0.27, 0.50
        rp = np.hypot((xx - cx_p) * 1.18, yy - cy_p)
        planet_ring = np.exp(-(((rp - 0.19) / 0.014) ** 2))
        planet_lat = (rp < 0.185).astype(np.float32) * (
            np.exp(-(((yy - cy_p) / 0.011) ** 2))
            + np.exp(-(((yy - (cy_p - 0.085)) / 0.009) ** 2))
            + np.exp(-(((yy - (cy_p + 0.085)) / 0.009) ** 2))
        ) * 0.55
        orb_ell = np.exp(-(((np.hypot((xx - cx_p) * 0.65, (yy - cy_p) * 1.90 - (xx - cx_p) * 0.42) - 0.22) / 0.011) ** 2))
        wave_y = 0.72 + 0.065 * np.sin(xx * 42.0) * np.exp(-(((xx - 0.72) / 0.22) ** 2))
        wave_line = ((xx > 0.48) & (xx < 0.94)).astype(np.float32) * np.exp(-(((yy - wave_y) / 0.013) ** 2))
        # Crisp Aurebesh telemetry headers: "TSF" (amber), "COMM" (cyan), "TELOS" (cyan)
        aur_hdr = render_aurebesh_text(S, S, "TSF", 0.52, 0.92, 0.64, 0.86, stroke=0.013)
        aur_mid = render_aurebesh_text(S, S, "COMM", 0.50, 0.93, 0.40, 0.58, stroke=0.011)
        aur_bot = render_aurebesh_text(S, S, "TELOS", 0.07, 0.46, 0.07, 0.22, stroke=0.0095)
        frame = (
            ((xx > 0.025) & (xx < 0.975) & ((np.abs(yy - 0.035) < 0.011) | (np.abs(yy - 0.965) < 0.011)))
            | ((yy > 0.025) & (yy < 0.975) & ((np.abs(xx - 0.035) < 0.011) | (np.abs(xx - 0.965) < 0.011)))
        ).astype(np.float32) * 0.65

        cyan_el = np.clip(planet_ring + planet_lat + wave_line + aur_mid + aur_bot + frame, 0.0, 1.0)
        amber_el = np.clip(orb_ell * 0.95 + aur_hdr, 0.0, 1.0)
        scr += np.array([0.18, 0.64, 0.72], dtype=np.float32) * cyan_el[:, :, None]
        scr += np.array([0.72, 0.48, 0.16], dtype=np.float32) * amber_el[:, :, None]
        scr = np.clip(scr * scan[:, :, None] * vig[:, :, None], 0.0, 0.70)

        scr_u8 = np.clip(np.rint(scr * 255.0), 0, 180).astype(np.uint8)
        scr_rgba = np.concatenate([scr_u8, np.full((S, S, 1), 255, dtype=np.uint8)], axis=-1)
        orm_scr = np.zeros((256, 256, 4), dtype=np.uint8)
        orm_scr[:, :, 0] = 250
        orm_scr[:, :, 1] = 44
        orm_scr[:, :, 2] = 10
        orm_scr[:, :, 3] = 255
        norm_flat = np.zeros((256, 256, 3), dtype=np.uint8)
        norm_flat[:, :, 0] = 128
        norm_flat[:, :, 1] = 128
        norm_flat[:, :, 2] = 255
        self._specs["ebo_holo_screen"] = dict(
            albedo=scr_rgba,
            normal=norm_flat,
            orm=orm_scr,
            emissive=scr_u8,
            emissive_strength=0.70,
            metallic=0.04,
            roughness=0.16,
        )

        # 7. Recessed Top Cyan Optical Holo-Emitter Lens (bloom-safe <= 0.72, Fresnel rings!)
        rx = (xx - 0.5) * 2.0
        ry = (yy - 0.5) * 2.0
        rad = np.hypot(rx, ry)
        core_glow = np.exp(-((rad / 0.46) ** 2)) * 0.78
        ring1 = np.exp(-(((rad - 0.58) / 0.055) ** 2)) * 0.65
        ring2 = np.exp(-(((rad - 0.80) / 0.045) ** 2)) * 0.52
        spokes = (np.clip(np.cos(np.arctan2(ry, rx) * 8.0), 0.0, 1.0) ** 10.0) * _smoothstep(0.28, 0.78, rad) * 0.25
        lens_i = np.clip(0.20 + core_glow + ring1 + ring2 + spokes, 0.0, 1.0)
        lens_rgb = np.zeros((S, S, 3), dtype=np.float32)
        lens_rgb[:, :, 0] = np.clip(0.08 + 0.16 * lens_i, 0.0, 0.26)
        lens_rgb[:, :, 1] = np.clip(0.26 + 0.42 * lens_i, 0.0, 0.68)
        lens_rgb[:, :, 2] = np.clip(0.32 + 0.42 * lens_i, 0.0, 0.72)
        lens_u8 = np.clip(np.rint(lens_rgb * 255.0), 0, 184).astype(np.uint8)
        lens_rgba = np.concatenate([lens_u8, np.full((S, S, 1), 255, dtype=np.uint8)], axis=-1)
        orm_lens = np.zeros((256, 256, 4), dtype=np.uint8)
        orm_lens[:, :, 0] = 250
        orm_lens[:, :, 1] = 36
        orm_lens[:, :, 2] = 16
        orm_lens[:, :, 3] = 255
        lens_h = 0.5 + 0.16 * np.cos(np.clip(rad, 0.0, 1.0) * math.pi * 0.5) + 0.08 * ring1 + 0.06 * ring2
        self._specs["ebo_holo_lens"] = dict(
            albedo=lens_rgba,
            normal=height_to_normal(lens_h, strength=2.2),
            orm=orm_lens,
            emissive=lens_u8,
            emissive_strength=0.72,
            metallic=0.06,
            roughness=0.14,
        )

        # 8. Subtle Cyan Collar Glow Band (visible in front/side/3-4 views, bloom-safe <= 0.70!)
        cyan_u8 = np.full((64, 64, 3), (44, 158, 178), dtype=np.uint8)
        cyan_rgba = np.concatenate([cyan_u8, np.full((64, 64, 1), 255, dtype=np.uint8)], axis=-1)
        self._specs["ebo_holo_cyan_glow"] = dict(
            albedo=cyan_rgba,
            normal=norm_flat,
            orm=orm_scr,
            emissive=cyan_u8,
            emissive_strength=0.70,
            metallic=0.06,
            roughness=0.18,
        )

        # 9. Warm Corellian Amber Tactile Status LEDs (bloom-safe <= 0.68)
        amb_u8 = np.full((64, 64, 3), (174, 118, 38), dtype=np.uint8)
        amb_rgba = np.concatenate([amb_u8, np.full((64, 64, 1), 255, dtype=np.uint8)], axis=-1)
        self._specs["ebo_holo_amber"] = dict(
            albedo=amb_rgba,
            normal=norm_flat,
            orm=orm_scr,
            emissive=amb_u8,
            emissive_strength=0.68,
            metallic=0.05,
            roughness=0.22,
        )


def _add_octa_prism(
    bm: bmesh.types.BMesh,
    z0: float,
    z1: float,
    r0: float,
    r1: float,
    center_xy: tuple[float, float] = (0.0, 0.0),
    bevel: float = 0.008,
    uv_scale: float = 1.4,
) -> None:
    """Builds a crisp chamfered octagonal Star Wars armored prism (closed, outward normals, clean UVs)."""
    sub = bmesh.new()
    cx, cy = center_xy
    bot_v = []
    top_v = []
    for i in range(8):
        ang = (i + 0.5) * (math.tau / 8.0)
        ca, sa = math.cos(ang), math.sin(ang)
        bot_v.append(sub.verts.new(Vector((cx + r0 * ca, cy + r0 * sa, z0))))
        top_v.append(sub.verts.new(Vector((cx + r1 * ca, cy + r1 * sa, z1))))
    for i in range(8):
        ni = (i + 1) % 8
        sub.faces.new((bot_v[i], bot_v[ni], top_v[ni], top_v[i]))
    sub.faces.new(list(reversed(bot_v)))
    sub.faces.new(top_v)
    bmesh.ops.recalc_face_normals(sub, faces=sub.faces)
    if bevel > 0.001:
        bmesh.ops.bevel(sub, geom=list(sub.edges), offset=bevel, segments=2, affect="EDGES")
    auto_box_uv(sub, scale=uv_scale)
    _merge_sub(bm, sub, recalc=False)


def build_pr_ebo_holo_proj(cache: EboHoloMaterialCache) -> list[bpy.types.Object]:
    """
    Hero 3951 BBY Ebon Hawk Cockpit Comm Holo-Projector Console Pedestal (`pr_ebo_holo_proj.glb`).
      - Grounded cleanly at Z = 0.000, height = 1.14 m, footprint <= 0.48 m x 0.48 m (R <= 0.24 m).
      - Front ergonomic cantilevered telemetry lectern faces UP & FORWARD (-Y/+Z) toward the Exile,
        with 100% unobstructed glowing canon Aurebesh screen, tactile comm keys, and brass dials!
      - ZERO English text (canon Aurebesh ONLY), bloom-safe cyan emitter lens & upper collar glow (<= 0.72).
    """
    bms = {k: bmesh.new() for k in ("olive", "gunmetal", "steel", "copper", "amber", "cyan")}

    # 1. HEAVY DECK-BOLTED CORELLIAN OCTAGONAL PLINTH (Z = 0.000 .. 0.145 m)
    _add_octa_prism(bms["gunmetal"], 0.000, 0.048, 0.238, 0.232, bevel=0.008)
    _add_octa_prism(bms["steel"],    0.044, 0.072, 0.222, 0.212, bevel=0.006)
    _add_octa_prism(bms["olive"],    0.068, 0.145, 0.208, 0.184, bevel=0.008)

    for i in range(4):
        ang = (i + 0.5) * (math.tau / 4.0)
        ca, sa = math.cos(ang), math.sin(ang)
        add_beveled_box(
            bms["gunmetal"],
            (ca * 0.205, sa * 0.205, 0.036),
            (0.088, 0.064, 0.070),
            bevel=0.008,
            rot_xyz=(0.0, 0.0, ang),
        )
        add_cylinder(
            bms["copper"],
            (ca * 0.225, sa * 0.225, 0.074),
            0.015, 0.013, 0.016,
            segs=12,
        )

    # 2. SCULPTED TAPERED OLIVE-SLATE PEDESTAL COLUMN & ARMOR RIBS (Z = 0.140 .. 0.780 m)
    _add_octa_prism(bms["olive"],    0.140, 0.740, 0.172, 0.148, bevel=0.008)
    _add_octa_prism(bms["gunmetal"], 0.420, 0.468, 0.174, 0.174, bevel=0.007)
    _add_octa_prism(bms["steel"],    0.728, 0.785, 0.166, 0.194, bevel=0.008)

    for i in range(4):
        ang = (i + 0.5) * (math.tau / 4.0)
        ca, sa = math.cos(ang), math.sin(ang)
        add_beveled_box(
            bms["steel"],
            (ca * 0.156, sa * 0.156, 0.440),
            (0.036, 0.030, 0.585),
            bevel=0.006,
            rot_xyz=(0.0, 0.0, ang),
        )
        for rz in (0.19, 0.44, 0.69):
            add_beveled_box(
                bms["copper"],
                (ca * 0.173, sa * 0.173, rz),
                (0.022, 0.024, 0.032),
                bevel=0.004,
                rot_xyz=(0.0, 0.0, ang),
            )

    # Twin recessed copper/brass power & signal feed conduit pipes climbing port & starboard flanks
    for sx in (-1.0, 1.0):
        for py in (-0.042, 0.042):
            add_tube_between(bms["copper"], (sx * 0.184, py, 0.11), (sx * 0.166, py, 0.76), 0.013, segs=12)
            for cz in (0.24, 0.44, 0.64):
                t = (cz - 0.11) / 0.65
                cx = sx * (0.184 * (1.0 - t) + 0.166 * t)
                add_torus_ring(bms["steel"], (cx, py, cz), 0.017, 0.0055, major_segs=14, minor_segs=8)
        rot_z = -math.pi * 0.5 if sx < 0 else math.pi * 0.5
        add_louver_vent(bms["gunmetal"], bms["steel"], (sx * 0.165, 0.0, 0.30), 0.12, 0.15, 0.020, n_slats=5, rot_xyz=(0.0, 0.0, rot_z))

    # Rear (+Y) armored maintenance hatch + cooling louver vent + mechanical clasp latch
    add_beveled_box(bms["gunmetal"], (0.0, 0.154, 0.34), (0.15, 0.024, 0.28), bevel=0.006)
    add_louver_vent(bms["gunmetal"], bms["steel"], (0.0, 0.162, 0.58), 0.15, 0.13, 0.020, n_slats=4, rot_xyz=(0.0, 0.0, math.pi))
    add_clasp_latch(bms["gunmetal"], bms["copper"], (0.0, 0.172, 0.34), w=0.055, h=0.075, depth=0.022, rot_xyz=(0.0, 0.0, math.pi))

    # Front (-Y) recessed Aurebesh service stencil surround bezel
    add_beveled_box(bms["gunmetal"], (0.0, -0.152, 0.30), (0.175, 0.024, 0.215), bevel=0.006)

    # 3. ERGONOMIC UPWARD-ANGLED OPERATOR TELEMETRY LECTERN (facing -Y/+Z toward the Exile!)
    # Coordinate frame of sloped lectern face:
    #   tilt = -0.62 rad (-35.5 deg around +X):
    #     local front normal (0, -1, 0) -> (0, -cos(0.62), +sin(0.62)) = (0, -0.814, +0.581) [FORWARD & UP!]
    #     local up tangent   (0,  0, 1) -> (0, +sin(0.62), +cos(0.62)) = (0, +0.581, +0.814) [UP THE SLOPE!]
    # Center of sloped screen deck surface sits at S0 = (0.0, -0.198, 0.858).
    tilt = -0.48
    n_f = Vector((0.0, -math.cos(abs(tilt)), math.sin(abs(tilt))))   # outward normal from sloped face
    t_u = Vector((0.0,  math.sin(abs(tilt)), math.cos(abs(tilt))))   # upward along sloped face
    s0 = Vector((0.0, -0.220, 0.842))

    # Lower wedge support strut bracing lectern back cleanly into the main column
    add_beveled_box(bms["gunmetal"], (0.0, -0.168, 0.742), (0.230, 0.140, 0.092), bevel=0.008)
    for sx in (-0.095, 0.095):
        add_tube_between(bms["steel"], (sx, -0.145, 0.655), (sx, -0.226, 0.752), 0.012, segs=10)

    # Main sloped lectern slab extended cleanly up to meet the raised visor lip
    slab_c = s0 + t_u * 0.008 - n_f * 0.022
    add_beveled_box(bms["gunmetal"], tuple(slab_c), (0.282, 0.044, 0.214), rot_xyz=(tilt, 0.0, 0.0), bevel=0.007)
    # Brushed-steel side cheek glare-guards framing the screen along left & right edges
    for sx in (-0.136, 0.136):
        ck_c = s0 + Vector((sx, 0.0, 0.0)) + n_f * 0.010 + t_u * 0.024
        add_beveled_box(bms["steel"], tuple(ck_c), (0.018, 0.030, 0.158), rot_xyz=(tilt, 0.0, 0.0), bevel=0.004)
    # Top armored visor lip shading the Aurebesh screen cleanly without clipping top telemetry bar
    visor_c = s0 + t_u * 0.104 + n_f * 0.018
    add_beveled_box(bms["olive"], tuple(visor_c), (0.288, 0.036, 0.020), rot_xyz=(tilt, 0.0, 0.0), bevel=0.005)
    # Lower wrist-rest bezel rail beneath the keypad row
    lip_c = s0 - t_u * 0.092 + n_f * 0.008
    add_beveled_box(bms["steel"], tuple(lip_c), (0.276, 0.024, 0.018), rot_xyz=(tilt, 0.0, 0.0), bevel=0.004)

    # 5 Crisp PROUD Backlit Tactile Comm Keys seated cleanly along lower slope (`-0.064 * t_u`, `+0.008 * n_f`)
    for ki in range(5):
        kx = -0.072 + ki * 0.036
        mat_k = "amber" if ki in (0, 4) else ("cyan" if ki == 2 else "steel")
        key_c = s0 + Vector((kx, 0.0, 0.0)) - t_u * 0.064 + n_f * 0.008
        add_beveled_box(bms[mat_k], tuple(key_c), (0.024, 0.014, 0.018), rot_xyz=(tilt, 0.0, 0.0), bevel=0.003)

    # Twin burnished copper rotary frequency knobs on outer flanks of lower keypad strip
    for sx in (-0.114, 0.114):
        knob_c = s0 + Vector((sx, 0.0, 0.0)) - t_u * 0.062 + n_f * 0.011
        add_cylinder(
            bms["copper"],
            tuple(knob_c),
            0.013, 0.011, 0.020,
            segs=12,
            rot_xyz=(math.pi * 0.5 + tilt, 0.0, 0.0),
        )

    # 4. ARMORED OPTICAL HOLO-EMITTER CROWN, FOCUSING VANES & SHROUD RING (Z = 0.785 .. 1.140 m)
    _add_octa_prism(bms["gunmetal"], 0.780, 0.935, 0.172, 0.192, bevel=0.009)
    _add_octa_prism(bms["olive"],    0.930, 1.032, 0.208, 0.204, bevel=0.008)

    # Recessed subtle luminous cyan optical collimator ring-slit around upper neck (visible from FRONT & 3/4!)
    add_torus_ring(bms["cyan"],     (0.0, 0.0, 1.036), 0.198, 0.0085, major_segs=32, minor_segs=8)

    # Heavy machined brushed-durasteel optical emitter shroud ring & recessed parabolic bowl
    add_torus_ring(bms["steel"],    (0.0, 0.0, 1.058), 0.188, 0.024, major_segs=32, minor_segs=12)
    add_torus_ring(bms["copper"],   (0.0, 0.0, 1.082), 0.158, 0.012, major_segs=32, minor_segs=10)
    add_torus_ring(bms["gunmetal"], (0.0, 0.0, 1.042), 0.132, 0.014, major_segs=28, minor_segs=10)

    add_lathe(
        bms["gunmetal"],
        [(0.182, 1.005), (0.182, 1.055), (0.145, 1.030), (0.002, 1.022)],
        segs=32,
        cap_bottom=True,
        cap_top=False,
    )

    # 4 radial armored emitter projector petals / focusing vanes rising cleanly to Z = 1.140 m
    for i in range(4):
        ang = i * (math.tau / 4.0) + math.pi * 0.25
        ca, sa = math.cos(ang), math.sin(ang)
        r_mat = Euler((0.0, 0.0, ang), "XYZ").to_matrix() @ Euler((0.0, -0.26, 0.0), "XYZ").to_matrix()
        add_beveled_box(
            bms["steel"],
            (ca * 0.194, sa * 0.194, 1.095),
            (0.026, 0.068, 0.095),
            bevel=0.005,
            rot_xyz=tuple(r_mat.to_euler("XYZ")),
        )
        r_fin = Euler((0.0, 0.0, ang), "XYZ").to_matrix() @ Euler((0.0, -0.52, 0.0), "XYZ").to_matrix()
        add_beveled_box(
            bms["copper"],
            (ca * 0.166, sa * 0.166, 1.112),
            (0.044, 0.022, 0.018),
            bevel=0.003,
            rot_xyz=tuple(r_fin.to_euler("XYZ")),
        )
        add_beveled_box(
            bms["amber"],
            (ca * 0.208, sa * 0.208, 1.015),
            (0.012, 0.028, 0.014),
            bevel=0.002,
            rot_xyz=(0.0, 0.0, ang),
        )

    for i in range(4):
        ang = i * (math.tau / 4.0)
        ca, sa = math.cos(ang), math.sin(ang)
        if i == 3:
            continue
        add_beveled_box(
            bms["gunmetal"],
            (ca * 0.204, sa * 0.204, 0.965),
            (0.032, 0.056, 0.115),
            bevel=0.005,
            rot_xyz=(0.0, 0.0, ang),
        )

    mat_map = {
        "olive": "ebo_holo_olive",
        "gunmetal": "ebo_holo_gunmetal",
        "steel": "ebo_holo_steel",
        "copper": "ebo_holo_copper",
        "amber": "ebo_holo_amber",
        "cyan": "ebo_holo_cyan_glow",
    }
    objs: list[bpy.types.Object] = []
    for k, bm in bms.items():
        if len(bm.verts) == 0:
            bm.free()
            continue
        auto_box_uv(bm, scale=1.35)
        obj = make_mesh_obj(f"ebo_holo_{k}", bm, cache.get(mat_map[k]), smooth=False)
        if obj is not None:
            objs.append(obj)

    # 5. DEDICATED 1:1 PLANAR UV FRONT AUREBESH STENCIL PLATE (facing -Y, Z=0.30, ZERO English!)
    bm_st = bmesh.new()
    add_quad_panel(bm_st, center=(0.0, -0.166, 0.30), width=0.148, height=0.186, rot_xyz=(0.0, 0.0, 0.0))
    ensure_positive_uvs(bm_st)
    obj_st = make_mesh_obj("ebo_holo_aurebesh_plate", bm_st, cache.get("ebo_holo_stencil"), smooth=False, recalc=False)
    if obj_st is not None:
        objs.append(obj_st)

    # 6. DEDICATED 1:1 PLANAR UV UPWARD-ANGLED AUREBESH TELEMETRY SCREEN (+7mm PROUD on lectern!)
    scr_c = s0 + t_u * 0.024 + n_f * 0.007
    bm_scr = bmesh.new()
    add_quad_panel(bm_scr, center=tuple(scr_c), width=0.236, height=0.118, rot_xyz=(tilt, 0.0, 0.0))
    ensure_positive_uvs(bm_scr)
    obj_scr = make_mesh_obj("ebo_holo_telemetry_screen", bm_scr, cache.get("ebo_holo_screen"), smooth=False, recalc=False)
    if obj_scr is not None:
        objs.append(obj_scr)

    # 7. DEDICATED DOMED CYAN OPTICAL HOLO-EMITTER LENS AT TOP (Z = 1.035..1.078 m, bloom-safe <= 0.72!)
    bm_lens = bmesh.new()
    uv_l = bm_lens.loops.layers.uv.verify()
    lens_r = 0.126
    segs = 32
    rings = 5
    ring_vs = []
    for ri in range(1, rings + 1):
        frac = ri / float(rings)
        rr = lens_r * frac
        zz = 1.038 + 0.038 * math.cos(frac * math.pi * 0.5)
        row = []
        for si in range(segs):
            a = (si / float(segs)) * math.tau
            row.append(bm_lens.verts.new(Vector((rr * math.cos(a), rr * math.sin(a), zz))))
        ring_vs.append(row)
    v_ctr = bm_lens.verts.new(Vector((0.0, 0.0, 1.076)))
    for si in range(segs):
        nsi = (si + 1) % segs
        f = bm_lens.faces.new((v_ctr, ring_vs[0][si], ring_vs[0][nsi]))
        for lp in f.loops:
            co = lp.vert.co
            lp[uv_l].uv = (0.5 + co.x / (2.0 * lens_r), 0.5 + co.y / (2.0 * lens_r))
    for ri in range(rings - 1):
        for si in range(segs):
            nsi = (si + 1) % segs
            f = bm_lens.faces.new((ring_vs[ri][si], ring_vs[ri + 1][si], ring_vs[ri + 1][nsi], ring_vs[ri][nsi]))
            for lp in f.loops:
                co = lp.vert.co
                lp[uv_l].uv = (0.5 + co.x / (2.0 * lens_r), 0.5 + co.y / (2.0 * lens_r))
    v_bot_c = bm_lens.verts.new(Vector((0.0, 0.0, 1.034)))
    for si in range(segs):
        nsi = (si + 1) % segs
        f = bm_lens.faces.new((v_bot_c, ring_vs[-1][nsi], ring_vs[-1][si]))
        for lp in f.loops:
            co = lp.vert.co
            lp[uv_l].uv = (0.5 - co.x / (2.0 * lens_r), 0.5 + co.y / (2.0 * lens_r))

    ensure_positive_uvs(bm_lens)
    obj_lens = make_mesh_obj("ebo_holo_emitter_lens", bm_lens, cache.get("ebo_holo_lens"), smooth=True, recalc=False)
    if obj_lens is not None:
        objs.append(obj_lens)

    return objs


# ==============================================================================
# 4. MAIN CLI ENTRYPOINT
# ==============================================================================

def main() -> None:
    argv = sys.argv[sys.argv.index("--") + 1 :] if "--" in sys.argv else []
    ap = argparse.ArgumentParser(description="Build 003ebo Telos IV Ascent Skybox & Ebon Hawk Comm Holo-Projector")
    ap.add_argument("--pack-dir", type=str, default=str(REPO_ROOT / "pack"), help="Target pack/ directory")
    ap.add_argument("--preview-out", type=str, default=None, help="Optional 6-panel cockpit skybox preview PNG path")
    ap.add_argument("--only", type=str, default=None, help="Optional comma filter: sky,holo")
    args = ap.parse_args(argv)

    pack_dir = Path(args.pack_dir)
    models_dir = pack_dir / "models"
    textures_dir = pack_dir / "textures"
    models_dir.mkdir(parents=True, exist_ok=True)
    textures_dir.mkdir(parents=True, exist_ok=True)

    only = {s.strip().lower() for s in args.only.split(",")} if args.only else {"sky", "holo"}

    with tempfile.TemporaryDirectory(prefix="pr_tel_ascent_") as tmp:
        tmp_dir = Path(tmp)

        if "sky" in only:
            sky_png = textures_dir / "pr_tel_ascent_sky.png"
            sky_rgb = generate_telos_ascent_sky_texture(sky_png)
            if args.preview_out:
                render_sky_cockpit_preview(sky_rgb, Path(args.preview_out))

            clear_scene()
            sky_objs = build_pr_tel_ascent_sky(sky_rgb, tmp_dir)
            sky_glb = models_dir / "pr_tel_ascent_sky.glb"
            bmin, bmax = export_odyssey_glb(sky_objs, sky_glb, target_min_z=None)
            sx, sy, sz = bmax[0] - bmin[0], bmax[1] - bmin[1], bmax[2] - bmin[2]
            kb = sky_glb.stat().st_size / 1024.0
            print(
                f"  [OK] {sky_glb.name:28s} | {kb:6.1f} KB | "
                f"size=({sx:.2f},{sy:.2f},{sz:.2f}) "
                f"X=[{bmin[0]:+.2f},{bmax[0]:+.2f}] Y=[{bmin[1]:+.2f},{bmax[1]:+.2f}] Z=[{bmin[2]:+.2f},{bmax[2]:+.2f}]"
            )

        if "holo" in only:
            clear_scene()
            cache = EboHoloMaterialCache(tmp_dir)
            holo_objs = build_pr_ebo_holo_proj(cache)
            holo_glb = models_dir / "pr_ebo_holo_proj.glb"
            bmin, bmax = export_odyssey_glb(holo_objs, holo_glb, target_min_z=0.0)
            sx, sy, sz = bmax[0] - bmin[0], bmax[1] - bmin[1], bmax[2] - bmin[2]
            kb = holo_glb.stat().st_size / 1024.0
            print(
                f"  [OK] {holo_glb.name:28s} | {kb:6.1f} KB | "
                f"size=({sx:.2f},{sy:.2f},{sz:.2f}) "
                f"X=[{bmin[0]:+.2f},{bmax[0]:+.2f}] Y=[{bmin[1]:+.2f},{bmax[1]:+.2f}] Z=[{bmin[2]:+.2f},{bmax[2]:+.2f}]"
            )


if __name__ == "__main__":
    main()
