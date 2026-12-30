#!/usr/bin/env python3
"""Clean-room 3951 BBY Star Wars panoramic planetary sky dome generator for Project Redemption.

Generates 11 crisp, seamless 3072x1024 panoramic sky textures in `pack/textures/pr_sky_*.png`
using exact 3D spherical direction math (zero wrap seams, zero polar distortion, true ray-traced
celestial spheres, perspective-foreshortened self-shadowed cloud decks, atmospheric scattering,
and layered lore-accurate Star Wars horizon silhouettes).

Coordinate convention (matches `engine/render/src/env_overhaul.rs::build_sky_dome_geometry`):
  - Horizontal u in [0, 1] -> azimuth phi = u * 2*pi (+X at u=0, +Y at u=0.25, -X at u=0.5, -Y at u=0.75)
  - Vertical v in [0, 1]:
      * Planetary domes: elev = +90 deg at v=0 down to -18 deg at v=1 (horizon 0 deg at v = 90/108 = 0.8333)
      * Full-sphere void/orbital domes (`ebon_void`, `peragus_void`, `telos_citadel`):
        elev = +90 deg at v=0 down to -90 deg at v=1 (horizon 0 deg at v = 0.50)

Every sun disc and celestial illumination vector is synchronized directly to the matching
`sun_direction` in `pack/lighting/planetary_lighting.toml` so cast shadows point directly away
from the visible sun in the sky.
"""
from __future__ import annotations

import math
import time
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path
from typing import Callable

import numpy as np
from PIL import Image

REPO_ROOT = Path(__file__).resolve().parent.parent.parent
TEX_DIR = REPO_ROOT / "pack" / "textures"

W = 3072
H = 1024


# ---------------------------------------------------------------------------
# Fast Vectorized 3D Spherical Noise & Utility Primitives (Zero Seams!)
# ---------------------------------------------------------------------------

def _norm(v: tuple[float, float, float]) -> np.ndarray:
    a = np.asarray(v, dtype=np.float32)
    return a / (np.linalg.norm(a) + 1e-8)


def _smoothstep(edge0: float | np.ndarray, edge1: float | np.ndarray, x: np.ndarray) -> np.ndarray:
    t = np.clip((x - edge0) / (edge1 - edge0 + 1e-8), 0.0, 1.0)
    return t * t * (3.0 - 2.0 * t)


def _hash3_grid(ix: np.ndarray, iy: np.ndarray, iz: np.ndarray, seed: int) -> np.ndarray:
    """Fast deterministic 3D integer hash returning float32 in [0, 1)."""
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


def value_noise_3d(x: np.ndarray, y: np.ndarray, z: np.ndarray, seed: int) -> np.ndarray:
    ix = np.floor(x).astype(np.int32)
    iy = np.floor(y).astype(np.int32)
    iz = np.floor(z).astype(np.int32)
    fx = x - ix
    fy = y - iy
    fz = z - iz
    ux = fx * fx * (3.0 - 2.0 * fx)
    uy = fy * fy * (3.0 - 2.0 * fy)
    uz = fz * fz * (3.0 - 2.0 * fz)

    n000 = _hash3_grid(ix, iy, iz, seed)
    n100 = _hash3_grid(ix + 1, iy, iz, seed)
    n010 = _hash3_grid(ix, iy + 1, iz, seed)
    n110 = _hash3_grid(ix + 1, iy + 1, iz, seed)
    n001 = _hash3_grid(ix, iy, iz + 1, seed)
    n101 = _hash3_grid(ix + 1, iy, iz + 1, seed)
    n011 = _hash3_grid(ix, iy + 1, iz + 1, seed)
    n111 = _hash3_grid(ix + 1, iy + 1, iz + 1, seed)

    nx00 = n000 + (n100 - n000) * ux
    nx10 = n010 + (n110 - n010) * ux
    nx01 = n001 + (n101 - n001) * ux
    nx11 = n011 + (n111 - n011) * ux
    nxy0 = nx00 + (nx10 - nx00) * uy
    nxy1 = nx01 + (nx11 - nx01) * uy
    return nxy0 + (nxy1 - nxy0) * uz


def fbm_3d(
    x: np.ndarray,
    y: np.ndarray,
    z: np.ndarray,
    seed: int,
    octaves: int = 5,
    lacunarity: float = 2.07,
    gain: float = 0.50,
) -> np.ndarray:
    val = np.zeros_like(x, dtype=np.float32)
    amp = 0.5
    norm = 0.0
    freq = 1.0
    for o in range(octaves):
        val += value_noise_3d(x * freq, y * freq, z * freq, seed + o * 97) * amp
        norm += amp
        freq *= lacunarity
        amp *= gain
    return val / norm


def ridged_3d(
    x: np.ndarray,
    y: np.ndarray,
    z: np.ndarray,
    seed: int,
    octaves: int = 5,
    lacunarity: float = 2.12,
    gain: float = 0.52,
) -> np.ndarray:
    val = np.zeros_like(x, dtype=np.float32)
    amp = 0.5
    norm = 0.0
    freq = 1.0
    for o in range(octaves):
        n = 1.0 - np.abs(value_noise_3d(x * freq, y * freq, z * freq, seed + o * 131) * 2.0 - 1.0)
        val += (n * n) * amp
        norm += amp
        freq *= lacunarity
        amp *= gain
    return val / norm


def value_noise_1d_periodic(phi: np.ndarray, freq: int, seed: int) -> np.ndarray:
    """1D periodic noise over azimuth phi in [0, 2*pi) with exact period 2*pi."""
    t = (phi / (2.0 * math.pi)) * freq
    i0 = np.floor(t).astype(np.int32)
    f = t - i0
    u = f * f * (3.0 - 2.0 * f)
    i0_m = np.mod(i0, freq)
    i1_m = np.mod(i0 + 1, freq)
    v0 = _hash3_grid(i0_m, np.zeros_like(i0_m), np.zeros_like(i0_m), seed)
    v1 = _hash3_grid(i1_m, np.zeros_like(i1_m), np.zeros_like(i1_m), seed)
    return v0 + (v1 - v0) * u


def fbm_1d_periodic(phi: np.ndarray, base_freq: int, seed: int, octaves: int = 5, gain: float = 0.52) -> np.ndarray:
    val = np.zeros_like(phi, dtype=np.float32)
    amp = 0.5
    norm = 0.0
    freq = base_freq
    for o in range(octaves):
        val += value_noise_1d_periodic(phi, freq, seed + o * 71) * amp
        norm += amp
        freq *= 2
        amp *= gain
    return val / norm


# ---------------------------------------------------------------------------
# Shared Direction Grids (Computed Once for Planetary vs Full-Sphere Domes)
# ---------------------------------------------------------------------------

def make_direction_grid(min_elev_deg: float = -18.0, max_elev_deg: float = 90.0):
    u = (np.arange(W, dtype=np.float32) + 0.5) / W
    v = (np.arange(H, dtype=np.float32) + 0.5) / H
    phi = u * (2.0 * math.pi)
    elev = np.radians(max_elev_deg * (1.0 - v) + min_elev_deg * v)

    cos_e = np.cos(elev)[:, None]
    sin_e = np.sin(elev)[:, None]
    cos_p = np.cos(phi)[None, :]
    sin_p = np.sin(phi)[None, :]

    dx = cos_e * cos_p
    dy = cos_e * sin_p
    dz = np.broadcast_to(sin_e, (H, W)).copy()
    elev_2d = np.broadcast_to(elev[:, None], (H, W))
    phi_2d = np.broadcast_to(phi[None, :], (H, W))
    return dx, dy, dz, elev_2d, phi_2d


PLANET_GRID = make_direction_grid(-18.0, 90.0)
VOID_GRID = make_direction_grid(-90.0, 90.0)


# ---------------------------------------------------------------------------
# Physically-Motivated Atmosphere, Clouds, Sun, Rings, Stars & Ray-Traced Planets
# ---------------------------------------------------------------------------

def sky_gradient(
    elev: np.ndarray,
    stops_deg: list[tuple[float, tuple[float, float, float]]],
) -> np.ndarray:
    """Smooth piecewise-linear + cubic-eased multi-stop atmospheric gradient by elevation (degrees)."""
    elev_deg = np.degrees(elev)
    out = np.zeros((H, W, 3), dtype=np.float32)
    # Sort ascending by elevation
    stops = sorted(stops_deg, key=lambda s: s[0])
    out[:, :, :] = np.array(stops[0][1], dtype=np.float32)
    for (e0, c0), (e1, c1) in zip(stops[:-1], stops[1:]):
        t = _smoothstep(e0, e1, elev_deg)
        c0_a = np.array(c0, dtype=np.float32)
        c1_a = np.array(c1, dtype=np.float32)
        out = out * (1.0 - t[:, :, None]) + c1_a * t[:, :, None]
        # Ensure lower stops hold cleanly below e0
    return out


def add_sun_and_scattering(
    img: np.ndarray,
    dx: np.ndarray,
    dy: np.ndarray,
    dz: np.ndarray,
    sun_dir: np.ndarray,
    halo_col: tuple[float, float, float],
    disc_col: tuple[float, float, float],
    halo_strength: float = 0.45,
    mie_strength: float = 0.35,
    disc_deg: float = 1.6,
    disc_strength: float = 0.85,
    horizon_warm_boost: float = 0.25,
) -> np.ndarray:
    cos_t = np.clip(dx * sun_dir[0] + dy * sun_dir[1] + dz * sun_dir[2], -1.0, 1.0)
    pos_c = np.maximum(cos_t, 0.0)
    elev_deg = np.degrees(np.arcsin(np.clip(dz, -1.0, 1.0)))
    above = _smoothstep(-4.0, 2.0, elev_deg)

    # Broad solar Rayleigh/Mie scattering + low-horizon warm belt toward sun
    broad = (pos_c ** 4.0) * (halo_strength * 0.78)
    horiz_band = np.exp(-((elev_deg - 3.0) / 14.0) ** 2) * (pos_c ** 1.8) * horizon_warm_boost
    # Tight photographic Henyey-Greenstein forward Mie corona (crisp core, no giant white blob)
    g = 0.88
    hg = (1.0 - g * g) / np.maximum((1.0 + g * g - 2.0 * g * cos_t) ** 1.5, 1e-4)
    mie = np.clip(hg * 0.012, 0.0, 1.2) * mie_strength
    corona = (pos_c ** 520.0) * (disc_strength * 0.75)

    r_rad = math.radians(disc_deg)
    disc = _smoothstep(math.cos(r_rad * 1.45), math.cos(r_rad * 0.65), cos_t) * disc_strength

    hc = np.array(halo_col, dtype=np.float32)
    dc = np.array(disc_col, dtype=np.float32)

    img = img + hc * ((broad + horiz_band + mie) * above)[:, :, None]
    img = img + dc * ((corona + disc) * above)[:, :, None]
    return img


def render_cloud_layer(
    img: np.ndarray,
    dx: np.ndarray,
    dy: np.ndarray,
    dz: np.ndarray,
    sun_dir: np.ndarray,
    *,
    seed: int,
    altitude: float = 1.0,
    scale: float = 1.6,
    coverage: float = 0.48,
    sharpness: float = 3.2,
    opacity: float = 0.78,
    lit_col: tuple[float, float, float],
    shadow_col: tuple[float, float, float],
    rim_col: tuple[float, float, float] | None = None,
    warp_amt: float = 0.45,
    stretch: tuple[float, float] = (1.0, 1.0),
    min_elev_deg: float = 1.5,
    fade_elev_deg: float = 14.0,
    octaves: int = 5,
    ridged: bool = False,
) -> np.ndarray:
    """Perspective-projected 3D cloud deck with directional sun self-shadowing & silver lining."""
    # Curved planetary atmosphere projection so clouds foreshorten realistically to the horizon
    # instead of stretching infinitely: solve intersection with shell of radius R_e + h.
    R_e = 18.0
    h_a = altitude
    dz_cl = np.maximum(dz, 0.015)
    t_shell = np.sqrt((R_e * dz_cl) ** 2 + 2.0 * R_e * h_a + h_a * h_a) - R_e * dz_cl
    # Cap far horizon distance gently for smooth atmospheric falloff
    t_shell = np.minimum(t_shell, 9.5)

    px = dx * t_shell * scale * stretch[0]
    py = dy * t_shell * scale * stretch[1]
    pz = (dz * t_shell + 1.0) * scale * 0.55

    # Domain warp for organic wind-sculpted cumulus / storm billows
    if warp_amt > 0.0:
        wx = fbm_3d(px * 0.7 + 4.1, py * 0.7 - 2.3, pz * 0.7, seed + 19, octaves=3) - 0.5
        wy = fbm_3d(px * 0.7 - 3.7, py * 0.7 + 5.9, pz * 0.7, seed + 43, octaves=3) - 0.5
        px_w = px + wx * warp_amt
        py_w = py + wy * warp_amt
    else:
        px_w, py_w = px, py

    if ridged:
        base = ridged_3d(px_w, py_w, pz, seed, octaves=octaves)
    else:
        base = fbm_3d(px_w, py_w, pz, seed, octaves=octaves)

    # Sample offset toward sun for volumetric self-shadowing & backlit silver linings
    step = 0.24 * scale
    if ridged:
        base_sun = ridged_3d(px_w + sun_dir[0] * step, py_w + sun_dir[1] * step, pz + sun_dir[2] * step * 0.4, seed, octaves=max(3, octaves - 1))
    else:
        base_sun = fbm_3d(px_w + sun_dir[0] * step, py_w + sun_dir[1] * step, pz + sun_dir[2] * step * 0.4, seed, octaves=max(3, octaves - 1))

    dens = np.clip((base - (1.0 - coverage)) * sharpness, 0.0, 1.0)
    dens = dens * dens * (3.0 - 2.0 * dens)

    # Elevation fade near horizon so distant clouds dissolve naturally into aerial haze
    elev_deg = np.degrees(np.arcsin(np.clip(dz, -1.0, 1.0)))
    horizon_fade = _smoothstep(min_elev_deg, fade_elev_deg, elev_deg)
    alpha = np.clip(dens * opacity * horizon_fade, 0.0, 1.0)

    # Directional lighting on cloud puffs
    cos_t = np.clip(dx * sun_dir[0] + dy * sun_dir[1] + dz * sun_dir[2], -1.0, 1.0)
    sun_diff = np.clip(0.55 + (base - base_sun) * 3.8 + np.maximum(cos_t, 0.0) * 0.30, 0.0, 1.0)
    # Thin backlit cloud edges catch bright golden/silver forward scatter near the sun
    silver = np.clip((1.0 - dens) * 1.8 * (np.maximum(cos_t, 0.0) ** 5.0), 0.0, 1.0)

    lc = np.array(lit_col, dtype=np.float32)
    sc = np.array(shadow_col, dtype=np.float32)
    rc = np.array(rim_col if rim_col is not None else lit_col, dtype=np.float32)

    cloud_rgb = sc * (1.0 - sun_diff[:, :, None]) + lc * sun_diff[:, :, None] + rc * (silver * 0.55)[:, :, None]
    return img * (1.0 - alpha[:, :, None]) + cloud_rgb * alpha[:, :, None]


def render_celestial_sphere(
    img: np.ndarray,
    dx: np.ndarray,
    dy: np.ndarray,
    dz: np.ndarray,
    center_az_deg: float,
    center_elev_deg: float,
    angular_radius_deg: float,
    sun_dir: np.ndarray,
    surface_fn: Callable[[np.ndarray, np.ndarray, np.ndarray, np.ndarray, np.ndarray], tuple[np.ndarray, np.ndarray]],
    atmo_rim_col: tuple[float, float, float],
    atmo_rim_strength: float = 0.45,
    sky_veil: float = 0.22,
    ambient_dark_boost: float = 0.03,
) -> np.ndarray:
    """Ray-traces a mathematically distortion-free 3D celestial sphere into the sky dome.

    `surface_fn(lx, ly, lz, ndotl, cos_view)` returns `(albedo_rgb, emissive_rgb)` in local
    sphere coordinates. Aerial `sky_veil` blends the shadowed night hemisphere smoothly into
    the foreground atmosphere (authentic daytime/twilight moon & sister-planet physics!).
    """
    az = math.radians(center_az_deg)
    el = math.radians(center_elev_deg)
    P = np.array([math.cos(el) * math.cos(az), math.cos(el) * math.sin(az), math.sin(el)], dtype=np.float32)

    # Local orthonormal basis on the celestial body
    up_ref = np.array([0.0, 0.0, 1.0], dtype=np.float32) if abs(P[2]) < 0.95 else np.array([1.0, 0.0, 0.0], dtype=np.float32)
    right = np.cross(up_ref, P)
    right /= np.linalg.norm(right) + 1e-8
    up = np.cross(P, right)
    up /= np.linalg.norm(up) + 1e-8

    # Sphere placed at distance D=1 with radius R = sin(angular_radius)
    sin_a = math.sin(math.radians(angular_radius_deg))
    cos_a = math.cos(math.radians(angular_radius_deg))

    dot_dp = dx * P[0] + dy * P[1] + dz * P[2]
    # Anti-aliased soft silhouette edge — strictly front hemisphere (`dot_dp > 0`) so no antipodal ghost!
    disc_sq = dot_dp * dot_dp - cos_a * cos_a
    halo_width = math.radians(angular_radius_deg * 0.14)
    halo_mask = (
        (dot_dp > 0.0).astype(np.float32)
        * _smoothstep(math.cos(math.radians(angular_radius_deg) + halo_width), cos_a, dot_dp)
        * (1.0 - _smoothstep(cos_a, cos_a + 0.002, dot_dp))
    )

    hit = (dot_dp > 0.0) & (disc_sq > 0.0)
    if not np.any(hit):
        return img

    # Ray-sphere closest intersection parameter t = dot_dp - sqrt(dot_dp^2 - cos^2(a))
    # Point on unit-center sphere: H = t * D, surface normal N = (H - P) / sin_a
    sqrt_d = np.sqrt(np.maximum(disc_sq[hit], 0.0))
    t_hit = dot_dp[hit] - sqrt_d
    hx = t_hit * dx[hit]
    hy = t_hit * dy[hit]
    hz = t_hit * dz[hit]

    nx = (hx - P[0]) / sin_a
    ny = (hy - P[1]) / sin_a
    nz = (hz - P[2]) / sin_a
    n_len = np.sqrt(nx * nx + ny * ny + nz * nz) + 1e-8
    nx /= n_len
    ny /= n_len
    nz /= n_len

    # Local planet coordinates for seamless 3D surface texturing
    lx = nx * right[0] + ny * right[1] + nz * right[2]
    ly = nx * up[0] + ny * up[1] + nz * up[2]
    lz = nx * P[0] + ny * P[1] + nz * P[2]

    ndotl = nx * sun_dir[0] + ny * sun_dir[1] + nz * sun_dir[2]
    cos_view = np.clip(-(nx * dx[hit] + ny * dy[hit] + nz * dz[hit]), 0.0, 1.0)

    albedo, emissive = surface_fn(lx, ly, lz, ndotl, cos_view)

    # Physically-grounded planetary shading: soft atmospheric terminator + twilight warmth + Fresnel limb
    day = _smoothstep(-0.14, 0.22, ndotl) * (0.14 + 0.86 * np.maximum(ndotl, 0.0))
    twilight = (np.exp(-((ndotl + 0.02) / 0.15) ** 2))[:, None] * np.array([0.16, 0.09, 0.05], dtype=np.float32)
    rim = ((1.0 - cos_view) ** 2.6) * _smoothstep(-0.18, 0.45, ndotl) * atmo_rim_strength
    rim_c = np.array(atmo_rim_col, dtype=np.float32)

    lit = albedo * (ambient_dark_boost + day[:, None] + twilight) + rim[:, None] * rim_c + emissive

    # Soft anti-aliased limb edge in TRUE angular distance (linear across ~3-4 pixels, zero blocky
    # stairsteps from sqrt(1 - r^2) infinite derivative at the silhouette!).
    ang_from_center = np.arccos(np.clip(dot_dp[hit], -1.0, 1.0))
    r_ang = math.radians(angular_radius_deg)
    feather_rad = math.radians(min(0.40, max(0.18, angular_radius_deg * 0.032)))
    edge_aa = _smoothstep(r_ang, r_ang - feather_rad, ang_from_center)
    sky_bg = img[hit]
    if sky_veil > 0.001:
        # Attenuate planetary reflectance through atmosphere and add foreground sky airglow
        atten = 1.0 - sky_veil * 0.35
        lit = np.clip(lit * atten + sky_bg * sky_veil, 0.0, 1.25)
    out = img.copy()
    out[hit] = sky_bg * (1.0 - edge_aa[:, None]) + lit * edge_aa[:, None]

    # Add delicate outer atmospheric limb glow strictly on the sunward limb arc
    p_dot_sun = float(P @ sun_dir)
    # Approximate outward limb direction relative to planet center `P`
    lx_o = dx - P[0] * dot_dp
    ly_o = dy - P[1] * dot_dp
    lz_o = dz - P[2] * dot_dp
    l_len = np.sqrt(lx_o * lx_o + ly_o * ly_o + lz_o * lz_o) + 1e-8
    limb_dot_sun = (lx_o * sun_dir[0] + ly_o * sun_dir[1] + lz_o * sun_dir[2]) / l_len
    sun_side = _smoothstep(-0.15, 0.55, limb_dot_sun + p_dot_sun * 0.35)
    out += np.array(atmo_rim_col, dtype=np.float32) * (halo_mask * sun_side * atmo_rim_strength * 0.34)[:, :, None]
    return out


def render_starfield(
    img: np.ndarray,
    dx: np.ndarray,
    dy: np.ndarray,
    dz: np.ndarray,
    *,
    seed: int = 101,
    density_scale: float = 1.0,
    brightness: float = 1.0,
    min_elev_deg: float = -90.0,
    fade_elev_deg: float = -90.0,
) -> np.ndarray:
    """Draws crisp anti-aliased sub-pixel pinpoint stars with realistic blackbody temperatures."""
    rng = np.random.default_rng(seed)
    out = img.copy()
    elev_deg_row = np.degrees(np.arcsin(np.clip(dz[:, 0], -1.0, 1.0)))

    # Star color palette (blue-white O/B, white A, warm cream F/G, pale gold K, faint amber M)
    palette = np.array(
        [
            [0.72, 0.84, 1.00],
            [0.86, 0.92, 1.00],
            [1.00, 0.99, 0.96],
            [1.00, 0.93, 0.80],
            [1.00, 0.84, 0.64],
        ],
        dtype=np.float32,
    )

    # 3 crisp pinpoint tiers (IMAX Star Wars deep-space sharpness, zero soft polka dots!)
    tiers = [
        (int(4200 * density_scale), 0.18, 0.50, 0.54),
        (int(950 * density_scale), 0.48, 0.88, 0.78),
        (int(140 * density_scale), 0.84, 1.18, 1.15),
    ]

    # Detect whether grid is full-sphere (-90..90) or planetary (-18..90)
    min_g = float(elev_deg_row[-1])
    max_g = float(elev_deg_row[0])
    px_per_deg_x = W / 360.0
    px_per_deg_y = H / (max_g - min_g)
    aspect_xy = px_per_deg_x / px_per_deg_y

    for count, b_min, b_max, sigma in tiers:
        if count <= 0:
            continue
        # Uniform random unit vectors on sphere so star density is physically uniform everywhere!
        u_rnd = rng.uniform(-1.0, 1.0, count)
        phi_rnd = rng.uniform(0.0, 2.0 * math.pi, count)
        el_deg = np.degrees(np.arcsin(u_rnd))

        # Keep only stars inside the dome's elevation span and above min_elev_deg
        keep = (el_deg >= max(min_g + 0.5, min_elev_deg)) & (el_deg <= max_g - 0.5)
        el_deg = el_deg[keep]
        phi_rnd = phi_rnd[keep]
        if len(el_deg) == 0:
            continue

        xs = (phi_rnd / (2.0 * math.pi)) * W
        ys = ((max_g - el_deg) / (max_g - min_g)) * H
        mags = rng.uniform(b_min, b_max, len(el_deg)) * brightness
        if fade_elev_deg > min_elev_deg:
            mags *= np.clip((el_deg - min_elev_deg) / (fade_elev_deg - min_elev_deg), 0.0, 1.0)
        cols = palette[rng.integers(0, len(palette), len(el_deg))]

        # Scale horizontal sigma by aspect_xy / cos(elev) so stars stay perfectly circular in 3D!
        cos_el = np.maximum(np.cos(np.radians(el_deg)), 0.16)
        rad_y = int(math.ceil(sigma * 2.6))

        for x0, y0, mag, col, ce in zip(xs, ys, mags, cols, cos_el):
            cx = int(round(x0))
            cy = int(round(y0))
            sig_x = min((sigma * aspect_xy) / ce, 5.5)
            rad_x = int(math.ceil(sig_x * 2.5))
            y_lo = max(0, cy - rad_y)
            y_hi = min(H, cy + rad_y + 1)
            yy = np.arange(y_lo, y_hi, dtype=np.float32)[:, None]
            xx_off_1d = np.arange(-rad_x, rad_x + 1, dtype=np.int32)
            xx_idx = (cx + xx_off_1d) % W
            dy_p = (yy - y0) / sigma
            dx_p = ((cx + xx_off_1d.astype(np.float32))[None, :] - x0) / sig_x
            w_g = np.exp(-0.5 * (dx_p * dx_p + dy_p * dy_p)) * mag
            # Subtle 4-point diffraction glint on the brightest hero stars
            if sigma > 1.4 and mag > 0.95:
                spike = np.exp(-np.abs(dy_p) * 3.5 - np.abs(dx_p) * 0.7) * 0.25 + np.exp(-np.abs(dx_p) * 3.5 - np.abs(dy_p) * 0.7) * 0.25
                w_g = np.maximum(w_g, spike * mag)
            out[y_lo:y_hi, xx_idx, :] += w_g[:, :, None] * col[None, None, :]

    return out


def render_orbital_ring(
    img: np.ndarray,
    dx: np.ndarray,
    dy: np.ndarray,
    dz: np.ndarray,
    sun_dir: np.ndarray,
    *,
    normal_vec: tuple[float, float, float],
    center_shift: tuple[float, float, float] = (0.0, 0.0, -0.36),
    ring_col: tuple[float, float, float] = (0.76, 0.84, 0.90),
    highlight_col: tuple[float, float, float] = (0.98, 0.96, 0.88),
    band_half_width: float = 0.011,
    opacity: float = 0.62,
    min_elev_deg: float = 3.0,
) -> np.ndarray:
    """Renders Citadel Station's iconic orbital ring arcing across Telos's sky in perspective."""
    n = _norm(normal_vec)
    # Shift apparent great circle subtly so the ring curves gracefully across the upper sky
    # like a low-orbit equatorial ring viewed from mid-latitude Telos!
    s = np.asarray(center_shift, dtype=np.float32)
    # Direction from ring center to sky point ~ normalize(dir - s)
    rx = dx - s[0]
    ry = dy - s[1]
    rz = dz - s[2]
    r_len = np.sqrt(rx * rx + ry * ry + rz * rz) + 1e-8
    rx /= r_len
    ry /= r_len
    rz /= r_len

    # Signed angular distance to the ring plane
    dist = np.abs(rx * n[0] + ry * n[1] + rz * n[2])

    # Local angle along the ring for spaced docking modules, pylons & structural truss rhythm
    u_ax = _norm((n[1], -n[0], 0.0)) if abs(n[2]) < 0.95 else np.array([1.0, 0.0, 0.0], dtype=np.float32)
    v_ax = np.cross(n, u_ax)
    ring_angle = np.arctan2(rx * v_ax[0] + ry * v_ax[1] + rz * v_ax[2], rx * u_ax[0] + ry * u_ax[1] + rz * u_ax[2])

    elev_deg = np.degrees(np.arcsin(np.clip(dz, -1.0, 1.0)))
    above = _smoothstep(min_elev_deg, min_elev_deg + 14.0, elev_deg)

    # Twin delicate orbital structural spine rails + inner translucent scaffolding band
    outer_band = np.exp(-((dist) / (band_half_width * 0.72)) ** 2) * 0.55
    rail_off = band_half_width * 0.56
    rail1 = np.exp(-((dist - rail_off) / (band_half_width * 0.16)) ** 2)
    rail2 = np.exp(-((dist + rail_off) / (band_half_width * 0.16)) ** 2)

    # Spaced Citadel Station module hubs & cross-struts along the ring
    hubs = np.clip(np.cos(ring_angle * 18.0), 0.0, 1.0) ** 14.0
    sub_nodes = np.clip(np.cos(ring_angle * 72.0 + 0.4), 0.0, 1.0) ** 10.0
    hub_mask = np.exp(-((dist) / (band_half_width * 1.45)) ** 2) * hubs * 0.85
    strut_mask = np.exp(-((dist) / (band_half_width * 0.95)) ** 2) * sub_nodes * 0.42

    # Tiny warm-cyan/amber station beacon lights along hubs
    beacons = np.exp(-((dist) / (band_half_width * 0.35)) ** 2) * (np.clip(np.cos(ring_angle * 36.0), 0.0, 1.0) ** 48.0)

    ring_alpha = np.clip((outer_band + (rail1 + rail2) * 0.65 + hub_mask + strut_mask) * opacity * above, 0.0, 0.92)
    sun_glint = np.clip(dx * sun_dir[0] + dy * sun_dir[1] + dz * sun_dir[2], 0.0, 1.0) ** 2.2

    rc = np.array(ring_col, dtype=np.float32)
    hc = np.array(highlight_col, dtype=np.float32)
    col = rc * (0.78 + 0.22 * (rail1 + rail2)[:, :, None]) + hc * (sun_glint * 0.55 + beacons * 0.45)[:, :, None]

    return img * (1.0 - ring_alpha[:, :, None]) + col * ring_alpha[:, :, None]


def composite_horizon_range(
    img: np.ndarray,
    elev: np.ndarray,
    phi: np.ndarray,
    height_deg_1d: np.ndarray,
    base_col: tuple[float, float, float],
    haze_col: tuple[float, float, float],
    *,
    haze_mix: float = 0.35,
    sun_dir: np.ndarray | None = None,
    sun_lit_col: tuple[float, float, float] | None = None,
    edge_soft_deg: float = 0.22,
    ridge_detail_seed: int | None = None,
) -> np.ndarray:
    """Composites a crisp, anti-aliased 360-degree terrain/city horizon silhouette layer."""
    elev_deg = np.degrees(elev)
    h_2d = height_deg_1d[None, :]
    mask = _smoothstep(h_2d + edge_soft_deg, h_2d - edge_soft_deg, elev_deg)

    # Vertical depth shading inside the ridge (fades subtly into valley mist near 0 deg)
    rel_h = np.clip((h_2d - elev_deg) / np.maximum(h_2d + 6.0, 1.0), 0.0, 1.0)
    bc = np.array(base_col, dtype=np.float32)
    hc = np.array(haze_col, dtype=np.float32)

    col = np.broadcast_to(bc, (H, W, 3)).copy()

    # Subtle slope-based sunlit ridge shading using horizontal derivative of height profile!
    if sun_dir is not None and sun_lit_col is not None:
        dh = np.roll(height_deg_1d, -1) - np.roll(height_deg_1d, 1)
        # Tangent along +phi is (-sin(phi), cos(phi), 0)
        tx = -np.sin(phi[0])
        ty = np.cos(phi[0])
        # Approximate sun illumination along ridge faces
        sun_face = np.clip(dh * (tx * sun_dir[0] + ty * sun_dir[1]) * 4.5 + 0.35, 0.0, 1.0)
        crest = _smoothstep(0.45, 0.0, rel_h)
        slc = np.array(sun_lit_col, dtype=np.float32)
        col = col * (1.0 - (sun_face[None, :] * crest * 0.55)[:, :, None]) + slc * (sun_face[None, :] * crest * 0.55)[:, :, None]

    if ridge_detail_seed is not None:
        # Organic vertical valley/spur tonal variation along the ridge (zero periodic zebra stripes!)
        n_coarse = fbm_1d_periodic(phi[0], 24, ridge_detail_seed, octaves=3)[None, :]
        n_fine = value_noise_1d_periodic(phi[0], 96, ridge_detail_seed + 11)[None, :]
        slope_shade = 0.86 + 0.24 * (n_coarse * 0.65 + n_fine * 0.35) * _smoothstep(0.95, 0.05, rel_h)
        col *= slope_shade[:, :, None]

    # Atmospheric aerial perspective blend into horizon haze
    local_haze = np.clip(haze_mix + (1.0 - haze_mix) * _smoothstep(0.0, -7.0, elev_deg) * 0.85, 0.0, 1.0)
    col = col * (1.0 - local_haze[:, :, None]) + hc * local_haze[:, :, None]
    return img * (1.0 - mask[:, :, None]) + col * mask[:, :, None]


def apply_subhorizon_fog_skirt(
    img: np.ndarray,
    elev: np.ndarray,
    fog_colour: tuple[float, float, float],
    start_deg: float = -1.5,
    full_deg: float = -12.0,
) -> np.ndarray:
    """Blends strictly below-horizon pixels smoothly into the module's exact fog_colour."""
    elev_deg = np.degrees(elev)
    t = _smoothstep(start_deg, full_deg, elev_deg)
    fc = np.array(fog_colour, dtype=np.float32)
    return img * (1.0 - t[:, :, None]) + fc * t[:, :, None]


def finalize_and_save(img: np.ndarray, filename: str, *, max_peak: float = 0.815) -> Path:
    """Soft-shoulders peaks strictly below glow.rs's 0.847 (216/255) G/B bloom threshold so
    sky domes NEVER bleed cyan/lime-green bloom halos over foreground roofs, ships, or cliffs."""
    img = np.maximum(img, 0.0)
    knee = 0.66
    over = np.maximum(img - knee, 0.0)
    span = max(max_peak - knee, 0.04)
    img = np.where(img > knee, knee + (span * over) / (over + span), img)
    arr = np.clip(img * 255.0 + 0.5, 0.0, 208.0).astype(np.uint8)
    out_path = TEX_DIR / filename
    Image.fromarray(arr, mode="RGB").save(out_path, format="PNG", optimize=True)
    return out_path


# ---------------------------------------------------------------------------
# 1. DANTOOINE — Golden-Hour Outer Rim Prairie (`pr_sky_dantooine.png`)
# ---------------------------------------------------------------------------

def build_dantooine() -> Path:
    dx, dy, dz, elev, phi = PLANET_GRID
    # Matches `601dan`/`603dan`/`605dan` sun_direction (azimuth 318 deg, elev 30 deg -> long golden shadows!)
    sun = _norm((0.642, -0.578, 0.502))
    fog = (0.36, 0.40, 0.43)

    img = sky_gradient(
        elev,
        [
            (-18.0, fog),
            (-2.0, (0.58, 0.50, 0.39)),
            (2.5, (0.86, 0.66, 0.41)),
            (9.0, (0.76, 0.65, 0.52)),
            (20.0, (0.44, 0.54, 0.66)),
            (42.0, (0.22, 0.38, 0.58)),
            (72.0, (0.14, 0.27, 0.48)),
            (90.0, (0.11, 0.22, 0.42)),
        ],
    )

    # Radiant golden-hour Outer Rim sun + broad apricot/gold Mie glow
    img = add_sun_and_scattering(
        img, dx, dy, dz, sun,
        halo_col=(0.98, 0.72, 0.38),
        disc_col=(1.00, 0.93, 0.76),
        halo_strength=0.40,
        mie_strength=0.38,
        disc_deg=1.7,
        disc_strength=0.92,
        horizon_warm_boost=0.34,
    )

    # Delicate pale crescent moon high in the cobalt sky opposite the sun (Dantooine's twin/minor moon)
    def dan_moon_surf(lx, ly, lz, ndotl, cos_view):
        crat = fbm_3d(lx * 4.5 + 1.2, ly * 4.5 - 0.8, lz * 4.5, 601, octaves=4)
        base = np.stack([0.74 + crat * 0.16, 0.73 + crat * 0.15, 0.70 + crat * 0.14], axis=-1)
        return base, np.zeros_like(base)

    img = render_celestial_sphere(
        img, dx, dy, dz,
        center_az_deg=195.0, center_elev_deg=34.0, angular_radius_deg=2.4,
        sun_dir=sun, surface_fn=dan_moon_surf,
        atmo_rim_col=(0.65, 0.78, 0.94), atmo_rim_strength=0.14,
        sky_veil=0.96, ambient_dark_boost=0.0,
    )

    # High feathery golden-lit Outer Rim cirrus wisps
    img = render_cloud_layer(
        img, dx, dy, dz, sun,
        seed=611, altitude=2.2, scale=1.55, coverage=0.52, sharpness=2.4,
        opacity=0.46, lit_col=(0.98, 0.88, 0.74), shadow_col=(0.56, 0.58, 0.66),
        rim_col=(1.00, 0.90, 0.68), warp_amt=0.65, stretch=(1.7, 0.75),
        min_elev_deg=5.0, fade_elev_deg=20.0, octaves=4,
    )

    # Sweeping golden-hour prairie cumulus decks catching warm amber undersides
    img = render_cloud_layer(
        img, dx, dy, dz, sun,
        seed=623, altitude=1.0, scale=1.40, coverage=0.58, sharpness=3.3,
        opacity=0.76, lit_col=(0.98, 0.84, 0.62), shadow_col=(0.40, 0.43, 0.52),
        rim_col=(1.00, 0.82, 0.48), warp_amt=0.45, stretch=(1.25, 0.90),
        min_elev_deg=2.0, fade_elev_deg=14.0, octaves=5,
    )

    # Far layered Dantooine flat-topped ochre sandstone mesas & rolling prairie hills
    p1d = phi[0]
    far_hills = 1.6 + fbm_1d_periodic(p1d, 6, 631, octaves=4) * 3.4
    # Carve iconic flat-topped Dantooine mesa plateaus
    mesa_raw = fbm_1d_periodic(p1d + 0.9, 8, 637, octaves=3)
    mesa_plateau = np.clip((mesa_raw - 0.52) * 5.5, 0.0, 1.0)
    far_mesa = np.maximum(far_hills, 1.4 + mesa_plateau * 4.2)

    img = composite_horizon_range(
        img, elev, phi, far_mesa,
        base_col=(0.34, 0.35, 0.34), haze_col=(0.66, 0.58, 0.47),
        haze_mix=0.58, sun_dir=sun, sun_lit_col=(0.76, 0.62, 0.44),
        edge_soft_deg=0.25,
    )

    near_plains = 0.3 + fbm_1d_periodic(p1d + 2.1, 10, 643, octaves=5) * 2.1
    img = composite_horizon_range(
        img, elev, phi, near_plains,
        base_col=(0.24, 0.25, 0.19), haze_col=(0.48, 0.45, 0.38),
        haze_mix=0.38, sun_dir=sun, sun_lit_col=(0.56, 0.46, 0.30),
        edge_soft_deg=0.18, ridge_detail_seed=649,
    )

    img = apply_subhorizon_fog_skirt(img, elev, fog, start_deg=-1.5, full_deg=-11.0)
    return finalize_and_save(img, "pr_sky_dantooine.png")


# ---------------------------------------------------------------------------
# 2. TELOS RESTORATION ZONE — Crisp Coastal Sky + Citadel Ring (`pr_sky_telos.png`)
# ---------------------------------------------------------------------------

def build_telos() -> Path:
    dx, dy, dz, elev, phi = PLANET_GRID
    # Matches `231tel`/`233tel` sun_direction
    sun = _norm((0.58, -0.48, 0.655))
    fog = (0.30, 0.40, 0.44)

    img = sky_gradient(
        elev,
        [
            (-18.0, fog),
            (-2.0, (0.44, 0.55, 0.58)),
            (3.0, (0.66, 0.77, 0.78)),
            (11.0, (0.50, 0.68, 0.76)),
            (26.0, (0.28, 0.50, 0.68)),
            (54.0, (0.15, 0.33, 0.55)),
            (90.0, (0.10, 0.23, 0.44)),
        ],
    )

    img = add_sun_and_scattering(
        img, dx, dy, dz, sun,
        halo_col=(0.94, 0.94, 0.80),
        disc_col=(1.00, 0.98, 0.90),
        halo_strength=0.34,
        mie_strength=0.32,
        disc_deg=1.5,
        disc_strength=0.88,
        horizon_warm_boost=0.16,
    )

    # ICONIC 3951 BBY LANDMARK: Citadel Station's colossal modular orbital ring sweeping overhead!
    # Tilted so it arches gracefully through azimuth ~35 deg (entry facing of 231tel) at +30..+42 deg!
    img = render_orbital_ring(
        img, dx, dy, dz, sun,
        normal_vec=(-0.56, -0.46, 0.69),
        center_shift=(0.0, 0.0, -0.22),
        ring_col=(0.68, 0.77, 0.85),
        highlight_col=(0.98, 0.96, 0.88),
        band_half_width=0.015,
        opacity=0.78,
        min_elev_deg=3.0,
    )

    # Enrich Citadel Station's orbital arc with modular restoration hubs, suspended biodome pods,
    # atmospheric processor pylons, and subtle descending shuttle contrails!
    n_r = _norm((-0.56, -0.46, 0.69))
    s_r = np.array([0.0, 0.0, -0.22], dtype=np.float32)
    rx = dx - s_r[0]
    ry = dy - s_r[1]
    rz = dz - s_r[2]
    r_len = np.sqrt(rx * rx + ry * ry + rz * rz) + 1e-8
    rx /= r_len
    ry /= r_len
    rz /= r_len
    signed_d = rx * n_r[0] + ry * n_r[1] + rz * n_r[2]
    u_ax = _norm((n_r[1], -n_r[0], 0.0))
    v_ax = np.cross(n_r, u_ax)
    ring_ang = np.arctan2(rx * v_ax[0] + ry * v_ax[1] + rz * v_ax[2], rx * u_ax[0] + ry * u_ax[1] + rz * u_ax[2])
    elev_deg_2d = np.degrees(elev)
    above_ring = _smoothstep(4.0, 18.0, elev_deg_2d)

    # Modular hexagonal restoration superstructures + ventral atmospheric-processor pylons
    # hanging beneath the ring (`signed_d < 0` points downward toward Telos's horizon)
    hub_wave = np.clip(np.cos(ring_ang * 14.0 + 0.25), 0.0, 1.0)
    major_hub = (hub_wave ** 16.0) * _smoothstep(0.030, 0.014, np.abs(signed_d))
    ventral_pylon = (hub_wave ** 42.0) * _smoothstep(-0.048, -0.026, signed_d) * _smoothstep(0.002, -0.008, signed_d)
    biodome_pod = (np.clip(np.cos(ring_ang * 14.0 + 0.25 + math.pi), 0.0, 1.0) ** 28.0) * np.exp(-((signed_d - 0.011) / 0.008) ** 2)
    truss_ribs = (np.clip(np.cos(ring_ang * 96.0), 0.0, 1.0) ** 8.0) * np.exp(-(signed_d / 0.010) ** 2) * 0.42

    sun_lit_r = np.clip(dx * sun[0] + dy * sun[1] + dz * sun[2], 0.0, 1.0)
    hull_shadow = np.array([0.46, 0.58, 0.70], dtype=np.float32)
    hull_sun = np.array([0.88, 0.91, 0.90], dtype=np.float32)
    dome_col = np.array([0.52, 0.76, 0.74], dtype=np.float32)
    top_rim = _smoothstep(-0.014, 0.014, signed_d)
    struct_col = hull_shadow * (1.0 - (top_rim * 0.65 + sun_lit_r * 0.25)[:, :, None]) + hull_sun * (top_rim * 0.65 + sun_lit_r * 0.25)[:, :, None]
    struct_a = np.clip((major_hub * 0.78 + ventral_pylon * 0.62 + truss_ribs) * above_ring * 0.76, 0.0, 0.84)
    img = img * (1.0 - struct_a[:, :, None]) + struct_col * struct_a[:, :, None]
    dome_a = np.clip(biodome_pod * above_ring * 0.72, 0.0, 0.78)
    img = img * (1.0 - dome_a[:, :, None]) + dome_col * dome_a[:, :, None]

    # Subtle descending orbital shuttle contrails departing directly FROM Citadel Station's orbital
    # ring arc toward the Restoration Zone horizon — evaluated analytically for silky-smooth arcs!
    phi_deg_2d = np.degrees(phi)

    def ring_elev_at_az(az_deg: float) -> float:
        """Solves the exact elevation (deg) on the orbital ring arc (`signed_d == 0`) at `az_deg`."""
        ar = math.radians(az_deg)
        ca, sa = math.cos(ar), math.sin(ar)
        # Bisect elevation in [5, 75] deg where `(dir - s_r) . n_r == 0`
        lo, hi = 5.0, 75.0
        for _ in range(28):
            mid = 0.5 * (lo + hi)
            mr = math.radians(mid)
            vx = math.cos(mr) * ca - float(s_r[0])
            vy = math.cos(mr) * sa - float(s_r[1])
            vz = math.sin(mr) - float(s_r[2])
            val = vx * float(n_r[0]) + vy * float(n_r[1]) + vz * float(n_r[2])
            if val < 0.0:
                lo = mid
            else:
                hi = mid
        return 0.5 * (lo + hi)

    for az_start, d_az_total, el_end, bend, opacity_c in [
        (16.0, 14.0, 12.5, 2.4, 0.28),
        (46.0, 13.0, 11.0, -2.2, 0.25),
        (78.0, 11.5, 9.5, 1.8, 0.20),
        (332.0, 15.0, 10.5, -2.4, 0.22),
    ]:
        el_start = ring_elev_at_az(az_start)
        # Build dense polyline (24 samples) and compute exact analytical distance to segments in bbox
        n_seg = 28
        ts = np.linspace(0.0, 1.0, n_seg + 1, dtype=np.float32)
        az_pts = az_start + d_az_total * ts + bend * np.sin(ts * math.pi)
        el_pts = el_start + (el_end - el_start) * (ts ** 1.12)

        az_min = float(az_pts.min()) - 2.0
        az_max = float(az_pts.max()) + 2.0
        el_min = max(4.0, float(el_pts.min()) - 1.5)
        el_max = min(88.0, float(el_pts.max()) + 1.5)

        y_lo = max(0, int(math.floor((90.0 - el_max) / 108.0 * H)))
        y_hi = min(H, int(math.ceil((90.0 - el_min) / 108.0 * H)))
        x_lo_raw = int(math.floor(az_min / 360.0 * W))
        x_hi_raw = int(math.ceil(az_max / 360.0 * W))
        if y_hi <= y_lo or x_hi_raw <= x_lo_raw:
            continue

        yy = np.arange(y_lo, y_hi, dtype=np.int32)
        xx_raw = np.arange(x_lo_raw, x_hi_raw + 1, dtype=np.int32)
        xx = xx_raw % W

        el_grid = elev_deg_2d[yy, 0][:, None]
        az_grid = (xx_raw.astype(np.float32) / W * 360.0)[None, :]

        # Exact closest-point distance along all segments (smooth continuous anti-aliased ribbon!)
        best_val = np.zeros((len(yy), len(xx)), dtype=np.float32)
        for s_i in range(n_seg):
            ax0, ay0 = float(az_pts[s_i]), float(el_pts[s_i])
            ax1, ay1 = float(az_pts[s_i + 1]), float(el_pts[s_i + 1])
            dx_s = ax1 - ax0
            dy_s = ay1 - ay0
            len2 = dx_s * dx_s + dy_s * dy_s + 1e-8
            u_p = np.clip(((az_grid - ax0) * dx_s + (el_grid - ay0) * dy_s) / len2, 0.0, 1.0)
            px_c = ax0 + u_p * dx_s
            py_c = ay0 + u_p * dy_s
            # Account for spherical azimuth compression (`cos(elev)`) so trail width stays uniform
            cos_m = max(math.cos(math.radians(0.5 * (ay0 + ay1))), 0.25)
            dist = np.sqrt(((az_grid - px_c) * cos_m) ** 2 + (el_grid - py_c) ** 2)
            t_loc = (s_i + u_p) / n_seg
            sig = 0.065 + 0.19 * (1.0 - t_loc)
            taper = (np.maximum(np.sin(t_loc * math.pi), 0.0) ** 0.55) * (0.30 + 0.70 * t_loc)
            val = np.exp(-0.5 * (dist / sig) ** 2) * taper
            best_val = np.maximum(best_val, val)

        trail_col = np.array([0.92, 0.94, 0.96], dtype=np.float32)
        img[np.ix_(yy, xx)] += trail_col[None, None, :] * (best_val * opacity_c)[:, :, None]

        # Tiny crisp sunlit shuttle pinpoint at the tip of the descending contrail
        az_tip = float(az_pts[-1])
        el_tip = float(el_pts[-1])
        cos_t = max(math.cos(math.radians(el_tip)), 0.25)
        dist_tip = np.sqrt(((az_grid - az_tip) * cos_t) ** 2 + (el_grid - el_tip) ** 2)
        glint = np.exp(-0.5 * (dist_tip / 0.11) ** 2) * 0.45
        img[np.ix_(yy, xx)] += np.array([0.98, 0.96, 0.88], dtype=np.float32)[None, None, :] * glint[:, :, None]

    # Crisp coastal marine cumulus clouds (partially passing IN FRONT of the distant orbital ring!)
    img = render_cloud_layer(
        img, dx, dy, dz, sun,
        seed=231, altitude=1.8, scale=1.5, coverage=0.48, sharpness=2.5,
        opacity=0.44, lit_col=(0.94, 0.96, 0.96), shadow_col=(0.52, 0.62, 0.72),
        rim_col=(1.00, 0.98, 0.90), warp_amt=0.55, stretch=(1.5, 0.85),
        min_elev_deg=5.0, fade_elev_deg=18.0, octaves=4,
    )
    img = render_cloud_layer(
        img, dx, dy, dz, sun,
        seed=239, altitude=0.95, scale=1.45, coverage=0.55, sharpness=3.6,
        opacity=0.72, lit_col=(0.94, 0.95, 0.90), shadow_col=(0.36, 0.47, 0.56),
        rim_col=(0.98, 0.96, 0.86), warp_amt=0.40, stretch=(1.2, 0.95),
        min_elev_deg=2.0, fade_elev_deg=13.0, octaves=5,
    )

    # Distant Telosian coastal bluffs & scarred ash-slate highlands + restored pine ridges
    p1d = phi[0]
    far_cliffs = 1.4 + fbm_1d_periodic(p1d, 7, 241, octaves=5) * 4.5
    img = composite_horizon_range(
        img, elev, phi, far_cliffs,
        base_col=(0.24, 0.34, 0.38), haze_col=(0.48, 0.60, 0.63),
        haze_mix=0.56, sun_dir=sun, sun_lit_col=(0.56, 0.64, 0.60),
        edge_soft_deg=0.22,
    )
    near_bluffs = 0.2 + fbm_1d_periodic(p1d + 1.4, 12, 247, octaves=5) * 2.5
    img = composite_horizon_range(
        img, elev, phi, near_bluffs,
        base_col=(0.16, 0.24, 0.22), haze_col=(0.35, 0.45, 0.48),
        haze_mix=0.35, sun_dir=sun, sun_lit_col=(0.36, 0.44, 0.34),
        edge_soft_deg=0.16, ridge_detail_seed=251,
    )

    img = apply_subhorizon_fog_skirt(img, elev, fog, start_deg=-1.5, full_deg=-11.0)
    return finalize_and_save(img, "pr_sky_telos.png")


# ---------------------------------------------------------------------------
# 3. TELOS POLAR PLATEAU — Glacial Sun + 22° Ice Halo (`pr_sky_telos_polar.png`)
# ---------------------------------------------------------------------------

def build_telos_polar() -> Path:
    dx, dy, dz, elev, phi = PLANET_GRID
    # Matches `261tel` sun_direction (crisp low polar sun ~32 deg)
    sun = _norm((0.58, 0.62, 0.528))
    fog = (0.46, 0.56, 0.68)

    img = sky_gradient(
        elev,
        [
            (-18.0, fog),
            (-2.0, (0.60, 0.69, 0.80)),
            (4.0, (0.74, 0.82, 0.90)),
            (14.0, (0.50, 0.64, 0.80)),
            (32.0, (0.26, 0.42, 0.64)),
            (62.0, (0.14, 0.24, 0.44)),
            (90.0, (0.09, 0.16, 0.34)),
        ],
    )

    img = add_sun_and_scattering(
        img, dx, dy, dz, sun,
        halo_col=(0.86, 0.92, 1.00),
        disc_col=(0.98, 0.99, 1.00),
        halo_strength=0.32,
        mie_strength=0.28,
        disc_deg=1.4,
        disc_strength=0.86,
        horizon_warm_boost=0.10,
    )

    # Arctic 22-degree ice-crystal parhelion halo (distinctive frozen Polar Plateau optics!)
    cos_t = np.clip(dx * sun[0] + dy * sun[1] + dz * sun[2], -1.0, 1.0)
    ang_deg = np.degrees(np.arccos(cos_t))
    ice_halo = np.exp(-((ang_deg - 22.0) / 1.35) ** 2) * _smoothstep(1.0, 10.0, np.degrees(elev))
    img += np.array([0.82, 0.90, 1.00], dtype=np.float32) * (ice_halo * 0.13)[:, :, None]

    # Faint high-altitude icy glacial aurora curtain shimmer in the deep northern zenith
    aur_n = ridged_3d(dx * 2.2 + 0.5, dy * 2.2 - 1.1, dz * 0.6, 261, octaves=3)
    aur_band = _smoothstep(24.0, 48.0, np.degrees(elev)) * _smoothstep(78.0, 52.0, np.degrees(elev))
    aur_mask = np.clip((aur_n - 0.62) * 3.0, 0.0, 1.0) * aur_band * 0.16
    img += np.array([0.38, 0.82, 0.78], dtype=np.float32) * aur_mask[:, :, None]

    # Faint distant orbital arc of Citadel Station low over the polar horizon
    img = render_orbital_ring(
        img, dx, dy, dz, sun,
        normal_vec=(0.18, -0.78, 0.60),
        center_shift=(0.0, 0.0, -0.45),
        ring_col=(0.76, 0.84, 0.92),
        highlight_col=(0.96, 0.98, 1.00),
        band_half_width=0.008,
        opacity=0.34,
        min_elev_deg=4.0,
    )

    # Wind-scoured arctic ice clouds & blowing polar overcast
    img = render_cloud_layer(
        img, dx, dy, dz, sun,
        seed=263, altitude=1.4, scale=1.6, coverage=0.52, sharpness=2.8,
        opacity=0.56, lit_col=(0.90, 0.94, 0.98), shadow_col=(0.46, 0.56, 0.69),
        rim_col=(0.98, 0.99, 1.00), warp_amt=0.60, stretch=(1.8, 0.7),
        min_elev_deg=2.0, fade_elev_deg=14.0, octaves=5,
    )

    # Jagged alpine snow-covered glacial mountain peaks all around 360 deg
    p1d = phi[0]
    peaks_far = 2.0 + (1.0 - np.abs(fbm_1d_periodic(p1d, 9, 269, octaves=5) * 2.0 - 1.0)) * 7.2
    img = composite_horizon_range(
        img, elev, phi, peaks_far,
        base_col=(0.36, 0.46, 0.60), haze_col=(0.64, 0.73, 0.84),
        haze_mix=0.45, sun_dir=sun, sun_lit_col=(0.88, 0.93, 0.98),
        edge_soft_deg=0.18,
    )
    peaks_near = 0.6 + (1.0 - np.abs(fbm_1d_periodic(p1d + 1.8, 13, 271, octaves=5) * 2.0 - 1.0)) * 4.0
    img = composite_horizon_range(
        img, elev, phi, peaks_near,
        base_col=(0.26, 0.36, 0.50), haze_col=(0.54, 0.64, 0.76),
        haze_mix=0.30, sun_dir=sun, sun_lit_col=(0.84, 0.90, 0.97),
        edge_soft_deg=0.14, ridge_detail_seed=277,
    )

    img = apply_subhorizon_fog_skirt(img, elev, fog, start_deg=-1.5, full_deg=-11.0)
    return finalize_and_save(img, "pr_sky_telos_polar.png")


# ---------------------------------------------------------------------------
# 4. TELOS CITADEL STATION ORBIT (`pr_sky_telos_citadel.png` for `201tel`–`222tel`)
# ---------------------------------------------------------------------------

def build_telos_citadel() -> Path:
    dx, dy, dz, elev, phi = VOID_GRID
    elev_deg = np.degrees(elev)
    phi_deg = np.degrees(phi)
    # Crisp high-angle orbital sun casting sunlit silver rims on Citadel Station & cloud decks
    sun = _norm((0.58, -0.50, 0.642))

    # 1. Deep crisp Star Wars orbital space with subtle cool cerulean-slate galactic dust band
    neb = fbm_3d(dx * 2.1 + 1.0, dy * 2.1 - 0.5, dz * 2.1, 201, octaves=4)
    band_tilt = np.exp(-((dz * 0.72 + dx * 0.45 - dy * 0.52) / 0.36) ** 2)
    img = np.zeros((H, W, 3), dtype=np.float32)
    img += np.array([0.010, 0.018, 0.032], dtype=np.float32)
    img += np.array([0.026, 0.044, 0.070], dtype=np.float32) * (np.clip(neb - 0.40, 0.0, 1.0) ** 1.7 * (0.45 + 0.55 * band_tilt))[:, :, None]

    # Crisp pinpoint Star Wars starfield across upper space dome
    img = render_starfield(img, dx, dy, dz, seed=205, density_scale=1.25, brightness=0.96, min_elev_deg=-10.0, fade_elev_deg=0.0)

    # Subtle orbital sun disc & cool-ivory solar corona high above the station
    img = add_sun_and_scattering(
        img, dx, dy, dz, sun,
        halo_col=(0.64, 0.78, 0.94),
        disc_col=(0.98, 0.97, 0.92),
        halo_strength=0.14,
        mie_strength=0.15,
        disc_deg=1.0,
        disc_strength=0.82,
        horizon_warm_boost=0.0,
    )

    # 2. SWEEPING CURVED HEALING TELOS IV BELOW CITADEL STATION (FULL 360° LOW-ORBIT VIEW!)
    # Gentle authentic planetary horizon curve so EVERY Citadel Station viewport (`201tel` WSW,
    # `202tel` S, `203-209tel`/`221tel` NW) sees Telos IV curving majestically beneath the station!
    hor_el_1d = (
        -4.2
        + 2.4 * np.cos(phi[0] - math.radians(178.0))
        + 0.75 * np.cos(2.0 * phi[0] - math.radians(52.0))
    ).astype(np.float32)
    hor_el = hor_el_1d[None, :]
    rel_el = elev_deg - hor_el  # < 0 is Telos IV planet surface; > 0 is orbital space above limb

    # Perspective curved-shell projection onto Telos IV's surface below the orbital station
    # (`depth` smoothly foreshortens terrain/clouds toward the curved horizon limb!)
    below_rad = np.radians(np.maximum(-rel_el, 0.08))
    # Distance to curved sphere beneath orbital altitude h_orb (smoothly bounded near limb)
    R_p = 7.2
    h_orb = 0.65
    sin_b = np.sin(below_rad)
    # Perspective ground radial distance (small at nadir, expands smoothly to horizon limb)
    ground_r = np.minimum(1.0 / (sin_b + 0.145), 6.2)
    px = dx * ground_r * 0.78
    py = dy * ground_r * 0.78
    pz = (dz * 0.55 - 0.65) * 0.78

    # Multi-scale high-resolution planetary continents, Darth Malak's ochre-gray bombardment basins,
    # healing emerald-gold Ithorian restoration zones, and crisp swirling atmospheric cloud strata!
    cont_lo = fbm_3d(px * 1.45 + 1.1, py * 1.45 - 0.7, pz * 1.45 + 0.4, 213, octaves=5)
    cont_hi = fbm_3d(px * 5.2 - 2.3, py * 5.2 + 1.7, pz * 5.2 - 0.9, 215, octaves=4)
    cont = cont_lo * 0.78 + cont_hi * 0.22
    scars = ridged_3d(px * 3.1 - 1.8, py * 3.1 + 1.3, pz * 3.1, 217, octaves=5)
    scars_fine = ridged_3d(px * 7.8 + 0.9, py * 7.8 - 3.1, pz * 7.8, 218, octaves=3)
    craters = ridged_3d(px * 2.2 + 3.2, py * 2.2 - 2.4, pz * 2.2, 219, octaves=4)
    rest_patch = fbm_3d(px * 2.6 - 0.6, py * 2.6 + 2.7, pz * 2.6, 223, octaves=5)
    # Crisp domain-warped swirling atmospheric cloud filaments & marine fronts
    cwx = fbm_3d(px * 1.5 + 2.4, py * 1.5 - 1.5, pz * 1.5, 227, octaves=3) - 0.5
    cwy = fbm_3d(px * 1.5 - 1.9, py * 1.5 + 2.8, pz * 1.5, 229, octaves=3) - 0.5
    clouds_lo = fbm_3d((px + cwx * 0.68) * 2.1, (py + cwy * 0.68) * 1.55, pz * 2.1, 233, octaves=5)
    clouds_hi = fbm_3d((px + cwx * 0.68) * 6.4, (py + cwy * 0.68) * 4.8, pz * 6.4, 235, octaves=3)
    clouds = clouds_lo * 0.74 + clouds_hi * 0.26

    # Shimmering pale-turquoise coastal shallows, reefs & deep cerulean Telosian oceans
    ocean_deep = np.array([0.038, 0.145, 0.265], dtype=np.float32)
    ocean_mid = np.array([0.065, 0.245, 0.365], dtype=np.float32)
    ocean_shal = np.array([0.115, 0.405, 0.475], dtype=np.float32)
    mid_m = _smoothstep(0.30, 0.44, cont)[:, :, None]
    shal_m = _smoothstep(0.43, 0.495, cont)[:, :, None]
    ocean_col = ocean_deep * (1.0 - mid_m) + ocean_mid * mid_m
    ocean_col = ocean_col * (1.0 - shal_m) + ocean_shal * shal_m

    # Sunward specular ocean glint catching orbital sunlight
    sun_az_cos = np.clip(dx * sun[0] + dy * sun[1], 0.0, 1.0)
    glint_m = (sun_az_cos ** 4.2) * _smoothstep(-48.0, -2.5, rel_el) * (1.0 - _smoothstep(0.47, 0.515, cont))
    ocean_col = ocean_col + np.array([0.24, 0.36, 0.40], dtype=np.float32) * (glint_m * 0.46)[:, :, None]

    # Scarred gray-ochre bombardment basins & cracked highlands vs verdant emerald-gold Ithorian zones
    scar_ochre = np.array([0.42, 0.31, 0.21], dtype=np.float32)
    scar_ash = np.array([0.24, 0.23, 0.23], dtype=np.float32)
    rest_emerald = np.array([0.12, 0.40, 0.24], dtype=np.float32)
    rest_gold = np.array([0.40, 0.50, 0.24], dtype=np.float32)

    land_m = _smoothstep(0.485, 0.518, cont)[:, :, None]
    scar_comb = scars * 0.55 + scars_fine * 0.25 + craters * 0.20
    scar_m = _smoothstep(0.48, 0.72, scar_comb)[:, :, None]
    rest_m = _smoothstep(0.45, 0.65, rest_patch)[:, :, None] * (1.0 - scar_m * 0.60)

    crat_t = _smoothstep(0.40, 0.72, craters * 0.65 + scars_fine * 0.35)[:, :, None]
    land_scar = scar_ash * (1.0 - crat_t) + scar_ochre * crat_t
    heal_t = _smoothstep(0.52, 0.74, rest_patch)[:, :, None]
    land_heal = rest_emerald * (1.0 - heal_t) + rest_gold * heal_t
    land_col = land_scar * (1.0 - rest_m) + land_heal * rest_m
    # Crisp topographic canyon/crater ridge relief shading
    land_col *= (0.82 + 0.34 * scars_fine)[:, :, None]

    # Delicate glowing emerald-gold Ithorian restoration biodome & agricultural terrace grids
    grid_lines = np.maximum(
        np.exp(-((np.sin(px * 26.0)) / 0.14) ** 2),
        np.exp(-((np.sin(py * 26.0)) / 0.14) ** 2),
    )
    bio_zone = _smoothstep(0.64, 0.80, rest_patch) * _smoothstep(0.505, 0.55, cont) * (1.0 - _smoothstep(0.58, 0.74, scar_comb))
    land_col = land_col + np.array([0.18, 0.38, 0.22], dtype=np.float32) * (bio_zone * (0.35 + 0.45 * grid_lines))[:, :, None]

    planet_rgb = ocean_col * (1.0 - land_m) + land_col * land_m

    # Cloud deck + crisp ground cloud shadow offset
    clouds_sh = fbm_3d((px + cwx * 0.68 + 0.06) * 2.1, (py + cwy * 0.68 - 0.05) * 1.55, pz * 2.1, 233, octaves=4)
    c_shadow = np.clip((clouds_sh - 0.49) * 2.6, 0.0, 0.58)
    planet_rgb *= (1.0 - c_shadow * 0.42)[:, :, None]

    # Broad planetary day/terminator modulation (bright sunward side, rich twilight opposite)
    day_hemi = 0.46 + 0.54 * _smoothstep(-0.65, 0.75, dx * sun[0] + dy * sun[1])
    planet_rgb *= day_hemi[:, :, None]

    # Sunlit crisp white-ivory atmospheric clouds
    c_alpha = np.clip((clouds - 0.495) * 3.5, 0.0, 0.88)
    c_lit = np.array([0.82, 0.86, 0.90], dtype=np.float32) * (0.50 + 0.50 * day_hemi[:, :, None])
    planet_rgb = planet_rgb * (1.0 - c_alpha[:, :, None]) + c_lit * c_alpha[:, :, None]

    # Limb atmospheric blue scattering veil thickening smoothly as you approach Telos's curved horizon!
    limb_t = _smoothstep(-28.0, -0.4, rel_el)
    atmo_col = np.array([0.24, 0.54, 0.82], dtype=np.float32) * (0.58 + 0.42 * day_hemi[:, :, None])
    planet_rgb = planet_rgb * (1.0 - (limb_t ** 1.65) * 0.68)[:, :, None] + atmo_col * ((limb_t ** 1.65) * 0.68)[:, :, None]

    # Crisp anti-aliased planetary limb + luminous curved sky-blue atmospheric limb glow!
    planet_mask = _smoothstep(0.35, -0.45, rel_el)
    img = img * (1.0 - planet_mask[:, :, None]) + planet_rgb * planet_mask[:, :, None]

    # Outer luminous blue atmospheric limb ribbon right above Telos IV's horizon!
    atmo_inner = np.exp(-((rel_el - 0.25) / 1.15) ** 2) * 0.52
    atmo_outer = np.exp(-((rel_el - 1.40) / 3.40) ** 2) * _smoothstep(-1.2, 0.8, rel_el) * 0.24
    atmo_limb_rgb = np.array([0.30, 0.64, 0.94], dtype=np.float32) * (0.62 + 0.38 * day_hemi[:, :, None])
    img = img + atmo_limb_rgb * (atmo_inner + atmo_outer)[:, :, None]

    # 3. MASSIVE MODULAR CITADEL STATION ORBITAL STRUCTURES FLANKING THE FULL 360° HORIZON!
    # 5 genuinely distinct asymmetric Old Republic archetypes (ZERO cookie-cutter clones!) linked
    # by sweeping multi-tier braced orbital trusses, curved skyway arcs, and distant ring modules!

    # 3a. Twin concentric orbital restoration ring spines (far outer ring + midground main spine)
    for ring_off, ring_h, ring_freq, ring_op, ring_col_t in [
        (4.8, 0.85, 192.0, 0.52, (0.20, 0.28, 0.38)),
        (2.4, 1.45, 132.0, 0.82, (0.25, 0.31, 0.38)),
    ]:
        r_lo = hor_el + ring_off + 0.65 * np.sin(phi + ring_off * 0.4)
        r_hi = r_lo + ring_h
        rail_lo = np.exp(-((elev_deg - r_lo) / 0.14) ** 2)
        rail_hi = np.exp(-((elev_deg - r_hi) / 0.14) ** 2)
        in_tr = _smoothstep(r_lo - 0.10, r_lo + 0.08, elev_deg) * _smoothstep(r_hi + 0.10, r_hi - 0.08, elev_deg)
        v_str = (np.clip(np.cos(phi * ring_freq), 0.0, 1.0) ** 14.0) * in_tr * 0.58
        d_str = (np.clip(np.cos(phi * ring_freq + (elev_deg - r_lo) * 2.4), 0.0, 1.0) ** 18.0) * in_tr * 0.34
        sp_a = np.clip(((rail_lo + rail_hi) * 0.70 + v_str + d_str) * ring_op, 0.0, 0.88)
        sp_c = np.array(ring_col_t, dtype=np.float32) * (0.65 + 0.55 * day_hemi[:, :, None])
        img = img * (1.0 - sp_a[:, :, None]) + sp_c * sp_a[:, :, None]
        rn = (np.clip(np.cos(phi * (ring_freq * 0.5)), 0.0, 1.0) ** 52.0) * np.exp(-((elev_deg - (r_lo + ring_h * 0.5)) / 0.14) ** 2)
        img += np.array([0.84, 0.74, 0.52], dtype=np.float32) * (rn * 0.44 * ring_op)[:, :, None]

    # 3b. Asymmetric Old Republic Citadel Station module builder (5 distinct silhouettes!)
    def stamp_citadel_module(
        az_center_deg: float,
        base_el_offset: float,
        scale: float,
        depth_haze: float,
        archetype: str,
        flip_x: bool,
        seed_local: int,
    ) -> None:
        nonlocal img
        cx_px = int(round((az_center_deg % 360.0) / 360.0 * W)) % W
        half_w_deg = 16.0 * scale
        half_w_px = int(math.ceil(half_w_deg / 360.0 * W)) + 8
        el_base_center = float(hor_el_1d[cx_px]) + base_el_offset
        el_lo = el_base_center - 12.5 * scale
        el_hi = el_base_center + 16.5 * scale

        y_lo = max(0, int(math.floor((90.0 - el_hi) / 180.0 * H)) - 4)
        y_hi = min(H, int(math.ceil((90.0 - el_lo) / 180.0 * H)) + 4)
        if y_hi <= y_lo:
            return

        xx_off = np.arange(-half_w_px, half_w_px + 1, dtype=np.int32)
        xx = (cx_px + xx_off) % W
        yy = np.arange(y_lo, y_hi, dtype=np.int32)

        lx_raw = (xx_off.astype(np.float32) / W) * 360.0 / scale
        lx = -lx_raw if flip_x else lx_raw
        ly = (elev_deg[yy, 0][:, None] - el_base_center) / scale
        lx_2d = lx[None, :]

        az_rad = math.radians(az_center_deg)
        tx = -math.sin(az_rad)
        ty = math.cos(az_rad)
        sun_side = float(tx * sun[0] + ty * sun[1]) * (-1.0 if flip_x else 1.0)
        sun_face = 0.55 + 0.45 * max(0.0, math.cos(az_rad) * float(sun[0]) + math.sin(az_rad) * float(sun[1]))

        hull_dark = np.array([0.10, 0.135, 0.185], dtype=np.float32)
        hull_mid = np.array([0.23, 0.285, 0.355], dtype=np.float32)
        hull_warm = np.array([0.30, 0.31, 0.33], dtype=np.float32)
        hull_lit = np.array([0.56, 0.62, 0.68], dtype=np.float32) * (0.72 + 0.28 * sun_face)
        haze_tint = np.array([0.15, 0.27, 0.42], dtype=np.float32)

        patch = img[np.ix_(yy, xx)].copy()
        win_glow = np.zeros_like(patch)

        def paint_hull(x0, x1, y0, y1, taper_top=0.0, taper_bot=0.0, shade_bias=0.0, bevel=0.25, window_rows=0, win_tint="amber", warm_hull=False):
            """Chamfered/trapezoidal Old Republic armored bulkhead with crisp panel seams & lit bay rows."""
            nonlocal patch, win_glow
            v_r = np.clip((ly - y0) / max(y1 - y0, 1e-4), 0.0, 1.0)
            inset = taper_bot * (1.0 - v_r) + taper_top * v_r
            xl = x0 + inset
            xr = x1 - inset
            m = (
                _smoothstep(xl - 0.07, xl + 0.07, lx_2d)
                * _smoothstep(xr + 0.07, xr - 0.07, lx_2d)
                * _smoothstep(y0 - 0.07, y0 + 0.07, ly)
                * _smoothstep(y1 + 0.07, y1 - 0.07, ly)
                * (xr > xl + 0.05).astype(np.float32)
            )
            if not np.any(m > 0.01):
                return
            u_r = np.clip((lx_2d - xl) / np.maximum(xr - xl, 1e-4), 0.0, 1.0)
            # Cylindrical/hexagonal facet shading + crisp top/sunward sunlit bevel
            facet = np.clip(0.28 + shade_bias + 0.50 * (u_r if sun_side >= 0 else (1.0 - u_r)) + 0.22 * v_r, 0.0, 1.0)
            rim_top = _smoothstep(0.86, 0.99, v_r) * bevel
            rim_side = (_smoothstep(0.87, 0.99, u_r) if sun_side >= 0 else _smoothstep(0.13, 0.01, u_r)) * bevel * 0.85
            h_seams = 1.0 - 0.14 * np.exp(-((np.sin(v_r * math.pi * max(3.0, (y1 - y0) * 1.6))) / 0.16) ** 2)
            v_ribs = 1.0 - 0.10 * np.exp(-((np.sin(u_r * math.pi * max(2.0, (x1 - x0) * 1.1))) / 0.14) ** 2)
            base_m = hull_warm if warm_hull else hull_mid
            col = hull_dark * (1.0 - facet[:, :, None]) + base_m * facet[:, :, None]
            col = col * (h_seams * v_ribs)[:, :, None] + (hull_lit - col) * np.clip(rim_top + rim_side, 0.0, 0.86)[:, :, None]
            col = col * (1.0 - depth_haze) + haze_tint * depth_haze
            patch = patch * (1.0 - m[:, :, None]) + col * m[:, :, None]

            if window_rows > 0:
                for rw in range(window_rows):
                    wy = y0 + (y1 - y0) * (0.20 + 0.62 * (rw + 0.5) / window_rows)
                    w_band = np.exp(-((ly - wy) / 0.068) ** 2) * _smoothstep(xl + 0.22, xl + 0.42, lx_2d) * _smoothstep(xr - 0.22, xr - 0.42, lx_2d)
                    seg_freq = max(5.5, (x1 - x0) * 3.4)
                    segs = _smoothstep(0.18, 0.55, np.cos((lx_2d - x0) * seg_freq + rw * 1.9 + seed_local))
                    lit_mod = _smoothstep(0.14, 0.55, np.sin((lx_2d - x0) * 1.85 + rw * 2.7 + seed_local * 0.7))
                    w_mask = m * w_band * segs * (0.30 + 0.70 * lit_mod) * (1.0 - depth_haze * 0.55)
                    wc = np.array([0.92, 0.72, 0.42], dtype=np.float32) if win_tint == "amber" else np.array([0.48, 0.78, 0.94], dtype=np.float32)
                    win_glow += wc[None, None, :] * (w_mask * 0.60)[:, :, None]

        def paint_truss(x0, x1, y_bot, y_top, freq=4.6):
            nonlocal patch
            in_b = (
                _smoothstep(x0 - 0.05, x0 + 0.05, lx_2d)
                * _smoothstep(x1 + 0.05, x1 - 0.05, lx_2d)
                * _smoothstep(y_bot - 0.05, y_bot + 0.05, ly)
                * _smoothstep(y_top + 0.05, y_top - 0.05, ly)
            )
            top_r = np.exp(-((ly - y_top) / 0.085) ** 2)
            bot_r = np.exp(-((ly - y_bot) / 0.085) ** 2)
            diag1 = np.exp(-((np.sin((lx_2d - ly * 1.15) * freq)) / 0.20) ** 2)
            diag2 = np.exp(-((np.sin((lx_2d + ly * 1.15) * freq)) / 0.20) ** 2)
            tm = np.clip((top_r + bot_r + (diag1 + diag2) * 0.52) * in_b, 0.0, 0.92)
            tc = hull_mid * (1.0 - depth_haze) + haze_tint * depth_haze
            patch = patch * (1.0 - tm[:, :, None]) + tc * tm[:, :, None]

        def paint_hangar_bay(xc, yc, hw, hh, tint=(0.94, 0.74, 0.42)):
            nonlocal patch, win_glow
            m = (
                _smoothstep(xc - hw - 0.06, xc - hw + 0.06, lx_2d)
                * _smoothstep(xc + hw + 0.06, xc + hw - 0.06, lx_2d)
                * _smoothstep(yc - hh - 0.06, yc - hh + 0.06, ly)
                * _smoothstep(yc + hh + 0.06, yc + hh - 0.06, ly)
            )
            # Dark recessed docking aperture with warm interior bay glow + cyan mag-shield rim
            inner = np.exp(-(((lx_2d - xc) / max(hw * 0.75, 0.1)) ** 2 + ((ly - yc) / max(hh * 0.65, 0.1)) ** 2))
            patch = patch * (1.0 - m[:, :, None]) + np.array([0.05, 0.07, 0.10], dtype=np.float32) * m[:, :, None]
            win_glow += np.array(tint, dtype=np.float32)[None, None, :] * (m * inner * 0.65 * (1.0 - depth_haze * 0.5))[:, :, None]

        def paint_biodome_ring(xc, yc, rx_d, ry_d):
            """Broad shallow geodesic Ithorian biodome perched on a wide Republic collector collar."""
            nonlocal patch, win_glow
            # Wide terraced collector collar underneath
            paint_hull(xc - rx_d * 1.18, xc + rx_d * 1.18, yc - 0.55, yc + 0.05, taper_bot=0.22, shade_bias=0.10, bevel=0.34, window_rows=1, win_tint="cyan")
            u_d = (lx_2d - xc) / rx_d
            v_d = (ly - yc) / ry_d
            r2 = u_d * u_d + v_d * v_d
            dome_m = _smoothstep(1.03, 0.94, r2) * _smoothstep(-0.04, 0.04, v_d)
            if not np.any(dome_m > 0.01):
                return
            canopy = _smoothstep(0.72, 0.0, v_d) * (0.55 + 0.45 * np.cos(u_d * 6.5 + seed_local))
            glass_rim = _smoothstep(0.50, 0.96, r2) * 0.62
            ribs_v = np.exp(-((np.cos(u_d * math.pi * 4.0)) / 0.11) ** 2) * 0.62
            ribs_h = np.exp(-((np.sin(v_d * math.pi * 2.5)) / 0.10) ** 2) * 0.42
            ribs = np.clip(ribs_v + ribs_h, 0.0, 0.80)
            dome_col = (
                np.array([0.12, 0.40, 0.32], dtype=np.float32) * (0.42 + 0.58 * canopy[:, :, None])
                + np.array([0.48, 0.72, 0.78], dtype=np.float32) * glass_rim[:, :, None]
            )
            dome_col = dome_col * (1.0 - ribs[:, :, None]) + hull_mid * ribs[:, :, None]
            dome_col = dome_col * (1.0 - depth_haze * 0.65) + haze_tint * (depth_haze * 0.65)
            patch = patch * (1.0 - dome_m[:, :, None]) + dome_col * dome_m[:, :, None]
            collar_light = np.exp(-((ly - yc) / 0.10) ** 2) * _smoothstep(1.06, 0.85, np.abs(u_d)) * (1.0 - depth_haze * 0.5)
            win_glow += np.array([0.28, 0.74, 0.56], dtype=np.float32)[None, None, :] * (collar_light * 0.44)[:, :, None]

        def paint_beacon(bx, by, bcol=(0.94, 0.34, 0.24)):
            nonlocal win_glow
            bg = np.exp(-((lx_2d - bx) ** 2 + (ly - by) ** 2) / (0.17 ** 2)) * (1.0 - depth_haze * 0.45)
            win_glow += np.array(bcol, dtype=np.float32)[None, None, :] * (bg * 0.70)[:, :, None]

        if archetype == "biodome_ring":
            # Monumental Ithorian Ecological Biodome Complex (asymmetric grand dome + twin satellite rings)
            paint_truss(-13.5, 13.5, -0.35, 0.55)
            paint_hull(-4.8, 3.6, -1.2, 2.2, taper_bot=0.65, shade_bias=0.06, bevel=0.34, window_rows=3, win_tint="amber")
            paint_hull(-1.4, 0.6, -7.8, -1.1, taper_bot=0.35, shade_bias=0.04, bevel=0.26, window_rows=2, win_tint="cyan")
            paint_hull(-9.8, -5.6, -0.6, 1.9, taper_bot=0.35, shade_bias=-0.04, bevel=0.28, window_rows=2, win_tint="cyan")
            paint_hull(5.2, 11.4, -0.8, 2.8, taper_top=0.35, shade_bias=0.10, bevel=0.30, window_rows=3, win_tint="amber", warm_hull=True)
            paint_hull(7.4, 9.2, -5.4, -0.8, taper_bot=0.25, shade_bias=0.08, bevel=0.22, window_rows=1, win_tint="cyan")
            paint_biodome_ring(-0.6, 2.25, 3.35, 1.85)
            paint_biodome_ring(-7.7, 1.95, 1.75, 1.05)
            paint_hull(8.1, 8.5, 2.8, 7.6, shade_bias=0.15, bevel=0.36)
            paint_beacon(8.3, 7.7, (0.94, 0.34, 0.24))
            paint_beacon(-0.4, -7.85, (0.48, 0.80, 0.96))

        elif archetype == "docking_concourse":
            # Sweeping Republic Starport Docking Concourse (cantilevered berthing arms + lit hangars!)
            paint_truss(-14.0, 14.0, 0.1, 1.15)
            paint_truss(-10.5, 6.0, 3.2, 4.0)
            # Massive horizontal concourse deck with illuminated docking hangars
            paint_hull(-8.8, 7.6, -0.9, 2.6, taper_top=0.35, taper_bot=0.45, shade_bias=0.08, bevel=0.34, window_rows=3, win_tint="amber")
            paint_hangar_bay(-5.4, 0.6, 1.35, 0.55, (0.94, 0.74, 0.42))
            paint_hangar_bay(-1.2, 0.6, 1.55, 0.62, (0.48, 0.82, 0.96))
            paint_hangar_bay(3.4, 0.6, 1.25, 0.52, (0.94, 0.74, 0.42))
            # Tall asymmetric Air-Traffic Control Spire on the starboard side
            paint_hull(2.4, 6.2, 2.6, 6.8, taper_top=0.42, shade_bias=0.14, bevel=0.38, window_rows=4, win_tint="cyan")
            paint_hull(3.3, 5.5, 6.8, 9.2, taper_top=0.20, shade_bias=0.18, bevel=0.40, window_rows=2, win_tint="amber")
            paint_hull(4.2, 4.55, 9.2, 13.2, shade_bias=0.20, bevel=0.42)
            # Cantilevered port freighter gantry arm + ventral fuel tanks
            paint_hull(-13.4, -9.2, -2.2, 1.4, taper_bot=0.30, shade_bias=-0.05, bevel=0.24, window_rows=2, win_tint="cyan")
            paint_hull(-5.8, -4.4, -6.2, -0.9, taper_bot=0.20, shade_bias=0.0, bevel=0.22, window_rows=1, win_tint="amber")
            paint_hull(-2.2, -0.6, -4.8, -0.9, taper_bot=0.20, shade_bias=0.06, bevel=0.22, window_rows=1, win_tint="cyan")
            paint_beacon(4.38, 13.3, (0.94, 0.34, 0.24))
            paint_beacon(-13.4, 1.5, (0.94, 0.72, 0.36))
            paint_beacon(13.6, 1.2, (0.94, 0.72, 0.36))

        elif archetype == "atmo_processor":
            # Colossal Telos Atmospheric-Processor & Shield-Generator Rig (deep descending columns!)
            paint_truss(-13.0, 13.0, 1.1, 2.1)
            # Three deep tapered atmospheric-intake pylons plunging toward Telos's cloud deck
            paint_hull(-5.4, -3.2, -9.6, 2.4, taper_bot=0.45, shade_bias=-0.02, bevel=0.28, window_rows=2, win_tint="cyan")
            paint_hull(-1.2, 1.4, -11.4, 3.6, taper_bot=0.55, shade_bias=0.08, bevel=0.34, window_rows=3, win_tint="cyan")
            paint_hull(3.4, 5.4, -8.8, 2.2, taper_bot=0.40, shade_bias=0.12, bevel=0.28, window_rows=2, win_tint="amber")
            # Upper collector crown & twin wide thermal radiator fins
            paint_hull(-6.8, 6.8, 2.2, 4.4, taper_top=0.40, shade_bias=0.10, bevel=0.34, window_rows=2, win_tint="amber", warm_hull=True)
            paint_hull(-12.2, -7.2, 2.6, 5.2, taper_top=0.18, shade_bias=-0.04, bevel=0.26, window_rows=1, win_tint="cyan")
            paint_hull(7.4, 12.0, 2.4, 4.8, taper_top=0.18, shade_bias=0.12, bevel=0.26, window_rows=1, win_tint="cyan")
            paint_hull(-2.4, 2.6, 4.4, 7.6, taper_top=0.45, shade_bias=0.16, bevel=0.38, window_rows=3, win_tint="cyan")
            paint_beacon(0.1, -11.45, (0.48, 0.84, 0.98))
            paint_beacon(-4.3, -9.65, (0.48, 0.84, 0.98))
            paint_beacon(4.4, -8.85, (0.48, 0.84, 0.98))
            paint_beacon(0.1, 7.75, (0.94, 0.34, 0.24))

        elif archetype == "residential_drum":
            # Broad Cylindrical Republic Residential & Promenade Module Cluster (KOTOR II 082-style!)
            paint_truss(-13.8, 13.8, -0.2, 0.75)
            # Wide twin terraced cylindrical habitat drums
            paint_hull(-10.4, -2.4, -1.2, 4.2, taper_top=0.30, taper_bot=0.30, shade_bias=0.04, bevel=0.34, window_rows=5, win_tint="amber", warm_hull=True)
            paint_hull(-9.2, -3.6, 4.2, 6.0, taper_top=0.25, shade_bias=0.10, bevel=0.36, window_rows=2, win_tint="cyan")
            paint_hull(0.6, 9.4, -1.0, 3.6, taper_top=0.25, taper_bot=0.35, shade_bias=0.12, bevel=0.34, window_rows=4, win_tint="amber")
            paint_biodome_ring(5.0, 3.65, 2.45, 1.35)
            # Connecting ventral skybridge & utility core
            paint_hull(-2.6, 0.8, -3.8, 1.4, taper_bot=0.30, shade_bias=0.02, bevel=0.24, window_rows=2, win_tint="cyan")
            paint_hull(-7.2, -5.6, -5.8, -1.2, taper_bot=0.25, shade_bias=-0.02, bevel=0.22, window_rows=1, win_tint="amber")
            paint_beacon(-6.4, 6.2, (0.94, 0.34, 0.24))
            paint_beacon(9.6, 3.6, (0.94, 0.72, 0.36))

        else:
            # "sensor_citadel": Sleek Republic Defense / Comm Relay Outpost along the outer ring
            paint_truss(-12.5, 12.5, 0.0, 0.85)
            paint_hull(-3.8, 3.8, -1.6, 2.8, taper_top=0.50, taper_bot=0.55, shade_bias=0.08, bevel=0.34, window_rows=3, win_tint="cyan")
            paint_hull(-1.8, 2.2, 2.8, 7.2, taper_top=0.40, shade_bias=0.14, bevel=0.38, window_rows=3, win_tint="amber")
            paint_hull(0.0, 0.38, 7.2, 12.6, shade_bias=0.20, bevel=0.44)
            paint_hull(-2.2, 2.6, 9.2, 9.65, shade_bias=0.16, bevel=0.32)
            paint_hull(-0.9, 1.1, -7.2, -1.6, taper_bot=0.32, shade_bias=0.05, bevel=0.26, window_rows=1, win_tint="cyan")
            paint_hull(-9.4, -5.8, -0.8, 2.0, taper_top=0.25, shade_bias=-0.04, bevel=0.26, window_rows=2, win_tint="amber")
            paint_hull(6.2, 10.2, -0.6, 2.4, taper_top=0.25, shade_bias=0.10, bevel=0.28, window_rows=2, win_tint="cyan")
            paint_beacon(0.19, 12.75, (0.94, 0.34, 0.24))
            paint_beacon(0.1, -7.25, (0.48, 0.82, 0.96))

        img[np.ix_(yy, xx)] = patch + win_glow

    # Distant background ring hubs (varied archetypes around 360°)
    for az_bg, el_off, sc, hz, arch, flp, sd in [
        (16.0, 3.4, 0.56, 0.48, "sensor_citadel", False, 301),
        (78.0, 3.6, 0.62, 0.44, "atmo_processor", True, 302),
        (166.0, 3.1, 0.58, 0.46, "residential_drum", False, 303),
        (232.0, 3.4, 0.60, 0.44, "biodome_ring", True, 304),
        (306.0, 3.5, 0.62, 0.44, "docking_concourse", False, 305),
        (344.0, 3.2, 0.54, 0.50, "sensor_citadel", True, 306),
    ]:
        stamp_citadel_module(az_bg, el_off, sc, hz, arch, flp, sd)

    # Hero foreground/midground Citadel Station modules aligned cleanly to EVERY viewport window!
    # - 122°..150° NW (`203tel`/`204tel`/`208tel`/`209tel`/`221tel` main orbital windows)
    # - 192°..216° WSW (`201tel` Docking Bay & Entertainment Promenade)
    # - 264°..288° S (`202tel` TSF / Residential & `222tel` Ravager approach)
    # - 46° NE (seamless 360° planetary ring panorama)
    for az_fg, el_off, sc, hz, arch, flp, sd in [
        (120.0, 1.7, 1.08, 0.14, "biodome_ring", False, 401),
        (146.0, 2.5, 0.78, 0.28, "atmo_processor", False, 402),
        (192.0, 1.5, 1.15, 0.12, "docking_concourse", False, 403),
        (216.0, 2.4, 0.78, 0.28, "biodome_ring", True, 404),
        (264.0, 1.8, 1.06, 0.15, "residential_drum", False, 405),
        (288.0, 2.6, 0.76, 0.30, "sensor_citadel", False, 406),
        (46.0, 2.0, 1.00, 0.18, "docking_concourse", True, 407),
        (96.0, 2.6, 0.72, 0.32, "residential_drum", True, 408),
    ]:
        stamp_citadel_module(az_fg, el_off, sc, hz, arch, flp, sd)

    # 4. LIVELY DISTANT ORBITAL SHUTTLE TRAFFIC (SMOOTH ARCING TRAILS + SHUTTLES + PATROL SHIPS!)
    shuttle_lanes = [
        # (az0, eo0, az1, eo1, arc_el, n_shuttles, col_trail)
        (104.0, 3.2, 160.0, 4.6, 2.6, 6, (0.48, 0.80, 0.96)),
        (118.0, 0.4, 148.0, -10.5, -2.2, 5, (0.94, 0.72, 0.42)),
        (174.0, 3.8, 226.0, 2.8, 2.4, 6, (0.48, 0.80, 0.96)),
        (188.0, 0.2, 214.0, -11.2, -1.9, 5, (0.94, 0.72, 0.42)),
        (246.0, 3.8, 298.0, 3.2, 2.5, 6, (0.50, 0.82, 0.96)),
        (260.0, 0.4, 286.0, -9.8, -1.8, 4, (0.94, 0.74, 0.44)),
        (26.0, 3.6, 86.0, 4.0, 2.2, 5, (0.50, 0.80, 0.96)),
        (312.0, 4.2, 358.0, 3.6, 2.0, 4, (0.92, 0.70, 0.42)),
    ]
    for lane_idx, (az0, eo0, az1, eo1, arc_el, n_sh, t_col) in enumerate(shuttle_lanes):
        tc = np.array(t_col, dtype=np.float32)
        d_az = ((az1 - az0 + 180.0) % 360.0) - 180.0
        for k_s in range(n_sh):
            t_head = (k_s + 0.35 + 0.25 * math.sin(lane_idx * 2.1 + k_s)) / n_sh
            t_head = max(0.08, min(0.95, t_head))
            trail_len = 0.095
            steps = 22
            for st in range(steps):
                frac = st / max(steps - 1, 1)
                t = max(0.0, t_head - (1.0 - frac) * trail_len)
                az_c = (az0 + d_az * t) % 360.0
                cx = int(round(az_c / 360.0 * W)) % W
                el_c = float(hor_el_1d[cx]) + eo0 + (eo1 - eo0) * t + arc_el * math.sin(t * math.pi)
                cy = int(round((90.0 - el_c) / 180.0 * H))
                if cy < 3 or cy >= H - 3:
                    continue
                yy = np.arange(cy - 3, cy + 4)
                xx = (cx + np.arange(-5, 6)) % W
                d_el = elev_deg[yy, 0][:, None] - el_c
                d_az_p = ((phi_deg[0, xx][None, :] - az_c + 180.0) % 360.0) - 180.0
                sig_el = 0.075 + 0.045 * (1.0 - frac)
                sig_az = 0.13 + 0.07 * (1.0 - frac)
                g = np.exp(-0.5 * ((d_el / sig_el) ** 2 + (d_az_p / sig_az) ** 2)) * (frac ** 1.55) * 0.30
                img[np.ix_(yy, xx)] += tc[None, None, :] * g[:, :, None]

            az_h = (az0 + d_az * t_head) % 360.0
            cx_h = int(round(az_h / 360.0 * W)) % W
            el_h = float(hor_el_1d[cx_h]) + eo0 + (eo1 - eo0) * t_head + arc_el * math.sin(t_head * math.pi)
            cy_h = int(round((90.0 - el_h) / 180.0 * H))
            if 4 <= cy_h < H - 4:
                yy = np.arange(cy_h - 3, cy_h + 4)
                xx = (cx_h + np.arange(-5, 6)) % W
                d_el = elev_deg[yy, 0][:, None] - el_h
                d_az_p = ((phi_deg[0, xx][None, :] - az_h + 180.0) % 360.0) - 180.0
                body = np.exp(-0.5 * ((d_el / 0.10) ** 2 + ((d_az_p - 0.14) / 0.24) ** 2))
                img[np.ix_(yy, xx)] = img[np.ix_(yy, xx)] * (1.0 - body[:, :, None] * 0.72) + np.array([0.44, 0.50, 0.56], dtype=np.float32) * (body * 0.72)[:, :, None]
                flare = np.exp(-0.5 * ((d_el / 0.10) ** 2 + (d_az_p / 0.15) ** 2)) * 0.68
                img[np.ix_(yy, xx)] += (tc * 0.65 + np.array([0.35, 0.35, 0.30], dtype=np.float32))[None, None, :] * flare[:, :, None]

    # 5. Subtle distant Old Republic Hammerhead-class patrol cruisers holding high orbit!
    for az_c, el_c, dir_s, sc_c in [
        (136.0, 11.5, 1.0, 1.0),
        (206.0, 10.2, -1.0, 0.85),
        (278.0, 12.8, 1.0, 0.75),
    ]:
        cx = int(round((az_c % 360.0) / 360.0 * W)) % W
        cy = int(round((90.0 - el_c) / 180.0 * H))
        if 12 <= cy < H - 12:
            yy = np.arange(cy - 10, cy + 11)
            xx = (cx + np.arange(-26, 27)) % W
            d_el = (elev_deg[yy, 0][:, None] - el_c) / sc_c
            d_az = ((((phi_deg[0, xx][None, :] - az_c + 180.0) % 360.0) - 180.0) * dir_s) / sc_c
            # Hammerhead bow (+d_az) + slender spine + triple stern engines (-d_az)
            bow = _smoothstep(0.65, 0.75, d_az) * _smoothstep(1.45, 1.35, d_az) * _smoothstep(0.42, 0.32, np.abs(d_el))
            spine = _smoothstep(-1.35, -1.25, d_az) * _smoothstep(0.75, 0.65, d_az) * _smoothstep(0.18, 0.10, np.abs(d_el))
            stern = _smoothstep(-1.55, -1.45, d_az) * _smoothstep(-1.10, -1.20, d_az) * _smoothstep(0.30, 0.22, np.abs(d_el))
            ship_m = np.clip(np.maximum(np.maximum(bow, spine), stern), 0.0, 1.0)
            hull_c = np.array([0.36, 0.42, 0.48], dtype=np.float32) * (0.72 + 0.38 * _smoothstep(-0.2, 0.25, d_el)[:, :, None])
            img[np.ix_(yy, xx)] = img[np.ix_(yy, xx)] * (1.0 - ship_m[:, :, None]) + hull_c * ship_m[:, :, None]
            # Subtle twin cyan Republic ion engines on stern
            eng = np.exp(-(((d_az + 1.56) / 0.16) ** 2 + (d_el / 0.16) ** 2)) * 0.75
            img[np.ix_(yy, xx)] += np.array([0.46, 0.78, 0.96], dtype=np.float32)[None, None, :] * eng[:, :, None]

    return finalize_and_save(img, "pr_sky_telos_citadel.png")


# ---------------------------------------------------------------------------
# 5. DXUN — Storm-Wracked Jungle Moon + LOOMING ONDERON (`pr_sky_dxun.png`)
# ---------------------------------------------------------------------------

def build_dxun() -> Path:
    dx, dy, dz, elev, phi = PLANET_GRID
    # Matches `401dxn`..`410dxn` storm-break sun_direction (azimuth 325 deg, elev 38 deg)
    sun = _norm((0.645, -0.452, 0.616))
    fog = (0.14, 0.20, 0.23)

    img = sky_gradient(
        elev,
        [
            (-18.0, fog),
            (-2.0, (0.17, 0.24, 0.27)),
            (5.0, (0.24, 0.33, 0.36)),
            (18.0, (0.18, 0.26, 0.31)),
            (42.0, (0.11, 0.17, 0.24)),
            (75.0, (0.07, 0.11, 0.17)),
            (90.0, (0.06, 0.09, 0.14)),
        ],
    )

    # Warm amber-gold storm-break glow piercing the brooding jungle cloud rift (softly diffused behind storm veil)
    img = add_sun_and_scattering(
        img, dx, dy, dz, sun,
        halo_col=(0.82, 0.68, 0.44),
        disc_col=(0.94, 0.84, 0.62),
        halo_strength=0.38,
        mie_strength=0.30,
        disc_deg=2.8,
        disc_strength=0.34,
        horizon_warm_boost=0.20,
    )

    # Background high storm veil BEHIND Onderon
    img = render_cloud_layer(
        img, dx, dy, dz, sun,
        seed=401, altitude=2.3, scale=1.3, coverage=0.54, sharpness=2.4,
        opacity=0.38, lit_col=(0.44, 0.50, 0.50), shadow_col=(0.13, 0.18, 0.23),
        rim_col=(0.76, 0.68, 0.50), warp_amt=0.60, stretch=(1.35, 0.9),
        min_elev_deg=3.0, fade_elev_deg=18.0, octaves=4,
    )

    # SHOWSTOPPER CANON LANDMARK: ONDERON LOOMING MASSIVE IN DXUN'S SKY!!
    # Positioned at azimuth 66 deg, elev +27 deg, radius 16.5 deg (33 deg across!!)
    # Visible directly in hero vistas of BOTH `401dxn` (facing 34 deg) AND `403dxn` (facing 90 deg)!
    def onderon_surf(lx, ly, lz, ndotl, cos_view):
        cont = fbm_3d(lx * 2.8 + 0.8, ly * 2.8 - 0.5, lz * 2.8 + 1.1, 405, octaves=5)
        mtn = ridged_3d(lx * 5.2 - 1.3, ly * 5.2 + 0.9, lz * 5.2, 407, octaves=4)
        # Swirling Onderon monsoon cyclones
        wx = fbm_3d(lx * 2.4 + 2.0, ly * 2.4, lz * 2.4, 409, octaves=3) - 0.5
        wy = fbm_3d(lx * 2.4, ly * 2.4 + 3.1, lz * 2.4, 411, octaves=3) - 0.5
        cyclone = fbm_3d((lx + wx * 0.7) * 3.4, (ly + wy * 0.7) * 2.1, lz * 3.4, 413, octaves=5)

        deep_sea = np.array([0.07, 0.20, 0.34], dtype=np.float32)
        shallows = np.array([0.11, 0.34, 0.42], dtype=np.float32)
        jungle = np.array([0.16, 0.32, 0.18], dtype=np.float32)
        highland = np.array([0.34, 0.36, 0.24], dtype=np.float32)

        land_m = _smoothstep(0.45, 0.53, cont)[:, None]
        coast_m = _smoothstep(0.40, 0.46, cont)[:, None] * (1.0 - land_m)
        mtn_m = _smoothstep(0.58, 0.78, mtn)[:, None] * land_m

        sea_c = deep_sea * (1.0 - coast_m) + shallows * coast_m
        land_c = jungle * (1.0 - mtn_m) + highland * mtn_m
        base = sea_c * (1.0 - land_m) + land_c * land_m

        # Swirling sunlit cream-white Onderon storm clouds
        c_m = np.clip((cyclone - 0.47) * 3.1, 0.0, 0.86)[:, None]
        base = base * (1.0 - c_m) + np.array([0.86, 0.88, 0.84], dtype=np.float32) * c_m

        # Tiny faint amber glint of Iziz walled city on the night/terminator side
        iziz = np.exp(-((lx - 0.12) ** 2 + (ly + 0.18) ** 2) / 0.0022) * _smoothstep(0.2, -0.25, ndotl)
        emissive = iziz[:, None] * np.array([0.92, 0.62, 0.24], dtype=np.float32) * 0.45
        return base, emissive

    img = render_celestial_sphere(
        img, dx, dy, dz,
        center_az_deg=66.0, center_elev_deg=27.0, angular_radius_deg=16.5,
        sun_dir=sun, surface_fn=onderon_surf,
        atmo_rim_col=(0.38, 0.68, 0.92), atmo_rim_strength=0.62,
        sky_veil=0.62, ambient_dark_boost=0.01,
    )

    # Foreground brooding Dxun rain-heavy storm clouds drifting partially in front of Onderon's lower limb!
    # Keep a dramatic storm-cloud rift around Onderon so the planet commands the sky!
    img = render_cloud_layer(
        img, dx, dy, dz, sun,
        seed=419, altitude=0.88, scale=1.50, coverage=0.58, sharpness=3.1,
        opacity=0.64, lit_col=(0.56, 0.56, 0.48), shadow_col=(0.09, 0.14, 0.17),
        rim_col=(0.86, 0.72, 0.44), warp_amt=0.55, stretch=(1.3, 0.95),
        min_elev_deg=2.0, fade_elev_deg=15.0, octaves=5,
    )

    # Subtle diagonal storm-shaft atmospheric rays breaking down from the sun rift
    cos_t = np.clip(dx * sun[0] + dy * sun[1] + dz * sun[2], 0.0, 1.0)
    shaft_n = fbm_1d_periodic(phi[0], 24, 421, octaves=3)[None, :]
    shafts = (cos_t ** 5.0) * np.clip(shaft_n - 0.42, 0.0, 1.0) * _smoothstep(0.0, 12.0, np.degrees(elev)) * _smoothstep(48.0, 18.0, np.degrees(elev))
    img += np.array([0.65, 0.58, 0.38], dtype=np.float32) * (shafts * 0.28)[:, :, None]

    # Layered dark Dxun jungle peaks & jagged canopy tree-line silhouettes
    p1d = phi[0]
    far_ridge = 2.0 + fbm_1d_periodic(p1d, 8, 431, octaves=5) * 4.8
    img = composite_horizon_range(
        img, elev, phi, far_ridge,
        base_col=(0.09, 0.14, 0.14), haze_col=(0.18, 0.25, 0.27),
        haze_mix=0.52, sun_dir=sun, sun_lit_col=(0.28, 0.32, 0.24),
        edge_soft_deg=0.22,
    )
    canopy = 0.6 + fbm_1d_periodic(p1d + 1.3, 18, 439, octaves=5) * 2.8 + value_noise_1d_periodic(p1d, 120, 443) * 0.7
    img = composite_horizon_range(
        img, elev, phi, canopy,
        base_col=(0.06, 0.10, 0.08), haze_col=(0.14, 0.20, 0.22),
        haze_mix=0.28, sun_dir=sun, sun_lit_col=(0.18, 0.24, 0.16),
        edge_soft_deg=0.14,
    )

    img = apply_subhorizon_fog_skirt(img, elev, fog, start_deg=-1.5, full_deg=-11.0)
    return finalize_and_save(img, "pr_sky_dxun.png")


# ---------------------------------------------------------------------------
# 6. ONDERON (IZIZ) — Regal Golden-Amber Dusk + LOOMING DXUN (`pr_sky_onderon.png`)
# ---------------------------------------------------------------------------

def build_onderon() -> Path:
    dx, dy, dz, elev, phi = PLANET_GRID
    # Matches `501ond`..`512ond` sun_direction (warm low-angle siege dusk at azimuth 248 deg, elev 29 deg)
    sun = _norm((-0.328, -0.810, 0.486))
    fog = (0.26, 0.24, 0.28)

    img = sky_gradient(
        elev,
        [
            (-18.0, fog),
            (-2.0, (0.44, 0.31, 0.26)),
            (3.0, (0.76, 0.49, 0.31)),
            (10.0, (0.64, 0.45, 0.36)),
            (22.0, (0.36, 0.31, 0.40)),
            (44.0, (0.19, 0.19, 0.31)),
            (74.0, (0.11, 0.12, 0.23)),
            (90.0, (0.08, 0.09, 0.19)),
        ],
    )

    # Faint high-twilight stars peeking through Onderon's deep zenith indigo
    img = render_starfield(img, dx, dy, dz, seed=501, density_scale=0.35, brightness=0.55, min_elev_deg=34.0, fade_elev_deg=58.0)

    # Warm humid golden-amber dusk sun + bronze sunset horizon glow
    img = add_sun_and_scattering(
        img, dx, dy, dz, sun,
        halo_col=(0.98, 0.62, 0.30),
        disc_col=(1.00, 0.88, 0.62),
        halo_strength=0.44,
        mie_strength=0.36,
        disc_deg=1.8,
        disc_strength=0.90,
        horizon_warm_boost=0.36,
    )

    # SHOWSTOPPER CANON LANDMARK: DXUN (THE DEMON MOON) LOOMING OVER IZIZ!!
    # Positioned at azimuth 332 deg, elev +26 deg, radius 11.5 deg (23 deg across!)
    # Directly visible above Iziz Spaceport (`501ond` entry faces 315 deg!) and skylines!
    def dxun_moon_surf(lx, ly, lz, ndotl, cos_view):
        jng = fbm_3d(lx * 3.5 - 0.7, ly * 3.5 + 1.2, lz * 3.5, 505, octaves=5)
        scars = ridged_3d(lx * 5.8 + 2.0, ly * 5.8 - 1.4, lz * 5.8, 507, octaves=4)
        storms = fbm_3d(lx * 4.0 + 0.5, ly * 2.4 + 2.2, lz * 4.0, 509, octaves=5)

        dark_jungle = np.array([0.13, 0.21, 0.15], dtype=np.float32)
        olive_canopy = np.array([0.24, 0.29, 0.18], dtype=np.float32)
        crater_rock = np.array([0.32, 0.27, 0.22], dtype=np.float32)

        m1 = _smoothstep(0.38, 0.62, jng)[:, None]
        m2 = _smoothstep(0.62, 0.82, scars)[:, None]
        base = dark_jungle * (1.0 - m1) + olive_canopy * m1
        base = base * (1.0 - m2 * 0.65) + crater_rock * (m2 * 0.65)

        # Turbulent Dxun grey-amber storm cloud streaks
        st_m = np.clip((storms - 0.48) * 2.8, 0.0, 0.78)[:, None]
        base = base * (1.0 - st_m) + np.array([0.64, 0.60, 0.54], dtype=np.float32) * st_m
        return base, np.zeros_like(base)

    img = render_celestial_sphere(
        img, dx, dy, dz,
        center_az_deg=332.0, center_elev_deg=26.0, angular_radius_deg=11.5,
        sun_dir=sun, surface_fn=dxun_moon_surf,
        atmo_rim_col=(0.88, 0.64, 0.42), atmo_rim_strength=0.44,
        sky_veil=0.68, ambient_dark_boost=0.01,
    )

    # Humid golden-lit monsoon cloud strata catching dusk fire on their bottoms
    img = render_cloud_layer(
        img, dx, dy, dz, sun,
        seed=517, altitude=1.7, scale=1.5, coverage=0.46, sharpness=2.7,
        opacity=0.45, lit_col=(0.94, 0.68, 0.44), shadow_col=(0.24, 0.22, 0.30),
        rim_col=(1.00, 0.76, 0.42), warp_amt=0.55, stretch=(1.5, 0.8),
        min_elev_deg=5.0, fade_elev_deg=18.0, octaves=4,
    )
    img = render_cloud_layer(
        img, dx, dy, dz, sun,
        seed=523, altitude=0.95, scale=1.4, coverage=0.48, sharpness=3.3,
        opacity=0.62, lit_col=(0.92, 0.64, 0.38), shadow_col=(0.20, 0.18, 0.24),
        rim_col=(1.00, 0.78, 0.44), warp_amt=0.42, stretch=(1.35, 0.85),
        min_elev_deg=2.5, fade_elev_deg=14.0, octaves=5,
    )

    # Distant misty Onderon jungle highlands behind Iziz
    p1d = phi[0]
    far_jng = 1.6 + fbm_1d_periodic(p1d, 7, 531, octaves=4) * 3.8
    img = composite_horizon_range(
        img, elev, phi, far_jng,
        base_col=(0.20, 0.19, 0.24), haze_col=(0.48, 0.38, 0.36),
        haze_mix=0.58, sun_dir=sun, sun_lit_col=(0.58, 0.42, 0.32),
        edge_soft_deg=0.24,
    )

    # ICONIC IZIZ WALLED CITY SILHOUETTE: stepped stone anti-beast ramparts, domed bastions & Royal Palace spires!
    iziz_h = np.full(W, 1.5, dtype=np.float32)
    rng = np.random.default_rng(541)
    # Massive stepped fortified wall segments & royal spires distributed around the 360° horizon
    for _ in range(44):
        cx = int(rng.integers(0, W))
        hw = int(rng.integers(18, 62))
        wall_h = float(rng.uniform(2.0, 4.4))
        idx = (np.arange(cx - hw, cx + hw + 1) % W)
        t_x = np.abs(np.arange(-hw, hw + 1, dtype=np.float32)) / max(hw, 1)
        # Stepped fortress profile (wide sloped base + crisp flat battlement top)
        prof = np.where(t_x < 0.72, wall_h, wall_h * np.clip((1.0 - t_x) / 0.28, 0.0, 1.0))
        iziz_h[idx] = np.maximum(iziz_h[idx], prof)

    # Regal tapered Iziz / Royal Palace domes & spires rising cleanly above the ramparts
    spire_centers = [int(W * a / 360.0) for a in (15, 58, 92, 138, 185, 224, 272, 308, 344)]
    for sc in spire_centers:
        hw = int(rng.integers(14, 30))
        sh = float(rng.uniform(4.8, 8.6))
        idx = (np.arange(sc - hw, sc + hw + 1) % W)
        t_x = np.abs(np.arange(-hw, hw + 1, dtype=np.float32)) / max(hw, 1)
        # Tapered Old Republic stepped pyramid + slender central needle spire
        dome = sh * 0.72 * np.sqrt(np.maximum(1.0 - (t_x / 0.85) ** 2, 0.0))
        needle = sh * np.exp(-((t_x / 0.14) ** 2))
        iziz_h[idx] = np.maximum(iziz_h[idx], np.maximum(dome, needle))

    img = composite_horizon_range(
        img, elev, phi, iziz_h,
        base_col=(0.16, 0.14, 0.18), haze_col=(0.36, 0.28, 0.28),
        haze_mix=0.38, sun_dir=sun, sun_lit_col=(0.56, 0.39, 0.26),
        edge_soft_deg=0.12,
    )

    # Subtle warm amber torch/window pinpricks recessed on the distant Iziz battlements
    elev_deg = np.degrees(elev)
    for _ in range(180):
        lx_i = int(rng.integers(0, W))
        max_h = float(iziz_h[lx_i])
        if max_h < 2.2:
            continue
        ly_deg = float(rng.uniform(0.5, max_h - 0.6))
        ly_i = int(round((90.0 - ly_deg) / 108.0 * H))
        if 1 <= ly_i < H - 1:
            img[ly_i - 1 : ly_i + 1, lx_i, :] += np.array([0.48, 0.32, 0.14], dtype=np.float32)
            img[ly_i - 1 : ly_i + 1, (lx_i + 1) % W, :] += np.array([0.36, 0.24, 0.10], dtype=np.float32)

    img = apply_subhorizon_fog_skirt(img, elev, fog, start_deg=-1.5, full_deg=-11.0)
    return finalize_and_save(img, "pr_sky_onderon.png")


# ---------------------------------------------------------------------------
# 7. KORRIBAN — Searing Ochre-Crimson Desert & Sith Canyons (`pr_sky_korriban.png`)
# ---------------------------------------------------------------------------

def build_korriban() -> Path:
    dx, dy, dz, elev, phi = PLANET_GRID
    # Matches `701kor` sun_direction (azimuth 235 deg, elev 30 deg -> dramatic oblique obelisk shadows!)
    sun = _norm((-0.497, -0.709, 0.500))
    fog = (0.37, 0.20, 0.15)

    img = sky_gradient(
        elev,
        [
            (-18.0, fog),
            (-2.0, (0.54, 0.29, 0.18)),
            (3.0, (0.80, 0.45, 0.24)),
            (11.0, (0.68, 0.35, 0.20)),
            (26.0, (0.44, 0.20, 0.14)),
            (52.0, (0.26, 0.11, 0.09)),
            (80.0, (0.17, 0.07, 0.07)),
            (90.0, (0.14, 0.06, 0.06)),
        ],
    )

    # Searing Korriban desert sun + hot dusty ochre Mie glare
    img = add_sun_and_scattering(
        img, dx, dy, dz, sun,
        halo_col=(0.98, 0.58, 0.28),
        disc_col=(1.00, 0.90, 0.68),
        halo_strength=0.45,
        mie_strength=0.44,
        disc_deg=2.0,
        disc_strength=0.95,
        horizon_warm_boost=0.32,
    )

    # Wind-torn arid desert dust streaks & high burnt-ochre cloud wisps
    img = render_cloud_layer(
        img, dx, dy, dz, sun,
        seed=701, altitude=1.8, scale=1.7, coverage=0.44, sharpness=2.4,
        opacity=0.44, lit_col=(0.88, 0.50, 0.28), shadow_col=(0.28, 0.12, 0.10),
        rim_col=(1.00, 0.72, 0.38), warp_amt=0.72, stretch=(2.1, 0.65),
        min_elev_deg=3.0, fade_elev_deg=18.0, octaves=5,
    )
    img = render_cloud_layer(
        img, dx, dy, dz, sun,
        seed=709, altitude=0.95, scale=1.45, coverage=0.40, sharpness=2.8,
        opacity=0.48, lit_col=(0.82, 0.44, 0.24), shadow_col=(0.30, 0.14, 0.11),
        rim_col=(0.98, 0.64, 0.32), warp_amt=0.50, stretch=(1.6, 0.8),
        min_elev_deg=1.5, fade_elev_deg=13.0, octaves=4,
    )

    # Sheer stratified red-sandstone Valley of the Dark Lords canyon mesas & jagged peaks
    p1d = phi[0]
    canyon_far = 2.5 + ridged_3d(np.cos(p1d) * 2.5, np.sin(p1d) * 2.5, np.zeros_like(p1d), 713, octaves=5) * 9.5
    # Terrace canyon tops into stepped sandstone mesas
    canyon_far = np.floor(canyon_far * 1.1) / 1.1 + (canyon_far * 1.1 - np.floor(canyon_far * 1.1)) * 0.45
    img = composite_horizon_range(
        img, elev, phi, canyon_far,
        base_col=(0.34, 0.15, 0.11), haze_col=(0.64, 0.34, 0.21),
        haze_mix=0.52, sun_dir=sun, sun_lit_col=(0.76, 0.40, 0.22),
        edge_soft_deg=0.20, ridge_detail_seed=719,
    )

    # Closer eroded sandstone canyon walls + distant monolithic Sith tomb pylons & obelisks!
    canyon_near = 1.0 + ridged_3d(np.cos(p1d + 1.1) * 3.8, np.sin(p1d + 1.1) * 3.8, np.ones_like(p1d), 727, octaves=5) * 5.8
    # Stamp subtle distant colossal Sith obelisk/statue monolith silhouettes along the Valley rim
    rng = np.random.default_rng(733)
    for az_m in (22, 74, 148, 212, 260, 286, 326):
        cx = int(W * az_m / 360.0)
        hw = int(rng.integers(6, 13))
        mh = float(rng.uniform(6.2, 9.8))
        idx = (np.arange(cx - hw, cx + hw + 1) % W)
        t_x = np.abs(np.arange(-hw, hw + 1, dtype=np.float32)) / max(hw, 1)
        obelisk = np.where(t_x < 0.55, mh, mh * np.clip((1.0 - t_x) / 0.45, 0.0, 1.0))
        canyon_near[idx] = np.maximum(canyon_near[idx], obelisk)

    img = composite_horizon_range(
        img, elev, phi, canyon_near,
        base_col=(0.24, 0.11, 0.08), haze_col=(0.48, 0.24, 0.16),
        haze_mix=0.34, sun_dir=sun, sun_lit_col=(0.64, 0.31, 0.17),
        edge_soft_deg=0.14, ridge_detail_seed=739,
    )

    img = apply_subhorizon_fog_skirt(img, elev, fog, start_deg=-1.5, full_deg=-11.0)
    return finalize_and_save(img, "pr_sky_korriban.png")


# ---------------------------------------------------------------------------
# 8. MALACHOR V — Shattered Crust & Force-Tempest Sky (`pr_sky_malachor.png`)
# ---------------------------------------------------------------------------

def build_malachor() -> Path:
    dx, dy, dz, elev, phi = PLANET_GRID
    # Matches `901mal`/`902mal` sun_direction (eerie storm-break rim light)
    sun = _norm((0.54, -0.48, 0.69))
    fog = (0.08, 0.12, 0.13)

    img = sky_gradient(
        elev,
        [
            (-18.0, fog),
            (-2.0, (0.10, 0.16, 0.16)),
            (4.0, (0.16, 0.26, 0.23)),
            (14.0, (0.12, 0.20, 0.20)),
            (32.0, (0.08, 0.11, 0.15)),
            (58.0, (0.07, 0.07, 0.12)),
            (90.0, (0.05, 0.05, 0.09)),
        ],
    )

    # Eerie sickly-emerald & bruised-violet Force-tempest glow in the upper storm vortex
    vortex_n = fbm_3d(dx * 2.5 + 1.4, dy * 2.5 - 0.8, dz * 2.5, 901, octaves=5)
    elev_deg = np.degrees(elev)
    emerald_rift = np.clip((vortex_n - 0.44) * 2.8, 0.0, 1.0) * _smoothstep(4.0, 24.0, elev_deg) * _smoothstep(70.0, 32.0, elev_deg)
    violet_rift = np.clip((0.54 - vortex_n) * 2.6, 0.0, 1.0) * _smoothstep(18.0, 48.0, elev_deg)
    img += np.array([0.14, 0.34, 0.26], dtype=np.float32) * (emerald_rift * 0.55)[:, :, None]
    img += np.array([0.22, 0.12, 0.34], dtype=np.float32) * (violet_rift * 0.45)[:, :, None]

    # Pale, ghost-filtered storm break aligned with `sun_direction` (diffused through storm cloud deck, no hard moon disc)
    img = add_sun_and_scattering(
        img, dx, dy, dz, sun,
        halo_col=(0.38, 0.66, 0.54),
        disc_col=(0.64, 0.86, 0.76),
        halo_strength=0.32,
        mie_strength=0.24,
        disc_deg=4.2,
        disc_strength=0.16,
        horizon_warm_boost=0.14,
    )

    # Heavy swirling ash/emerald/violet tempest clouds behind shattered crust islands
    img = render_cloud_layer(
        img, dx, dy, dz, sun,
        seed=907, altitude=1.8, scale=1.45, coverage=0.64, sharpness=2.8,
        opacity=0.68, lit_col=(0.30, 0.48, 0.40), shadow_col=(0.06, 0.07, 0.10),
        rim_col=(0.48, 0.78, 0.62), warp_amt=0.75, stretch=(1.3, 1.0),
        min_elev_deg=2.0, fade_elev_deg=14.0, octaves=5,
    )

    # Atmospheric internal sheet-lightning glows pulsing inside distant storm-cloud anvil cells
    # (far more cinematic & natural on a static dome than frozen 2D zigzag lines!)
    az_deg_2d = np.degrees(phi)
    for b_az, b_el, rx_l, ry_l, col_l in [
        (42.0, 26.0, 14.0, 7.5, (0.34, 0.78, 0.62)),
        (162.0, 34.0, 16.0, 8.5, (0.50, 0.34, 0.82)),
        (294.0, 22.0, 13.0, 6.5, (0.32, 0.72, 0.58)),
    ]:
        daz_l = ((az_deg_2d - b_az + 180.0) % 360.0) - 180.0
        del_l = elev_deg - b_el
        glow_l = np.exp(-((daz_l / rx_l) ** 2 + (del_l / ry_l) ** 2))
        vein_l = np.clip((ridged_3d(dx * 5.0 + b_az, dy * 5.0, dz * 5.0, 913, octaves=3) - 0.62) * 3.2, 0.0, 1.0)
        img += np.array(col_l, dtype=np.float32) * (glow_l * (0.28 + 0.55 * vein_l))[:, :, None]

    # SHOWSTOPPER CANON LANDMARK: SHATTERED PLANETARY CRUST SLABS SUSPENDED IN GRAVITY SHEAR!!
    # Jagged floating continental crust fragments hovering across +14..+46 deg elevation
    # (Concentrated prominently across azimuth 0..120 deg where `901mal` entry faces 34 deg!)
    crust_specs = [
        # (az_deg, elev_deg, rx_deg, ry_deg, tilt_rad, seed)
        (28.0, 25.0, 11.5, 4.2, -0.18, 921),
        (56.0, 33.0, 9.0, 3.6, 0.22, 922),
        (88.0, 20.0, 13.0, 4.5, -0.12, 923),
        (12.0, 37.0, 6.0, 2.4, 0.30, 924),
        (145.0, 28.0, 10.5, 3.8, 0.16, 925),
        (215.0, 24.0, 12.0, 4.0, -0.24, 926),
        (275.0, 31.0, 9.5, 3.4, 0.19, 927),
        (338.0, 22.0, 8.5, 3.2, -0.15, 928),
        # Smaller tumbling crustal shards & ruined warship debris silhouettes
        (44.0, 19.0, 3.5, 1.5, 0.42, 929),
        (72.0, 27.0, 4.2, 1.6, -0.35, 930),
        (110.0, 34.0, 4.8, 1.8, 0.25, 931),
        (312.0, 28.0, 4.0, 1.6, -0.28, 932),
    ]
    az_deg_2d = np.degrees(phi)
    for caz, cel, rx_d, ry_d, tilt, cseed in crust_specs:
        # Wrap azimuth delta cleanly into [-180, 180]
        daz = ((az_deg_2d - caz + 180.0) % 360.0) - 180.0
        delv = elev_deg - cel
        # Only process local bounding box for speed
        box = (np.abs(daz) < rx_d * 1.9) & (np.abs(delv) < ry_d * 2.2)
        if not np.any(box):
            continue
        bx = daz[box]
        by = delv[box]
        ct, st = math.cos(tilt), math.sin(tilt)
        lx = (bx * ct - by * st) / rx_d
        ly = (bx * st + by * ct) / ry_d
        # Jagged angular fractured rock boundary via ridged noise
        n_edge = ridged_3d(lx * 2.2 + cseed, ly * 2.2 - cseed, np.zeros_like(lx), cseed, octaves=4)
        n_tex = fbm_3d(lx * 4.5, ly * 4.5, np.ones_like(lx) * cseed, cseed + 5, octaves=4)
        # Flatter broken upper crust, jagged hanging underside stalactite crags
        rad = np.sqrt(lx * lx + (ly * np.where(ly < 0, 0.85, 1.35)) ** 2)
        shape = 1.0 - rad + (n_edge - 0.45) * 0.62
        mask = _smoothstep(0.0, 0.08, shape)
        # Eerie emerald/violet underside rim glow from the shattered planet below!
        under_rim = _smoothstep(0.35, -0.55, ly) * _smoothstep(0.28, 0.02, shape)
        top_lit = _smoothstep(-0.1, 0.65, ly) * 0.26
        rock_col = (
            np.array([0.07, 0.09, 0.10], dtype=np.float32) * (0.65 + 0.70 * n_tex[:, None])
            + np.array([0.22, 0.34, 0.30], dtype=np.float32) * top_lit[:, None]
            + np.array([0.28, 0.68, 0.50], dtype=np.float32) * (under_rim * 0.62)[:, None]
        )
        # Blend gently with atmospheric ash perspective
        rock_col = rock_col * 0.78 + img[box] * 0.22
        img[box] = img[box] * (1.0 - mask[:, None]) + rock_col * mask[:, None]

    # Foreground dark ash storm wisps passing across lower fragments
    img = render_cloud_layer(
        img, dx, dy, dz, sun,
        seed=941, altitude=0.82, scale=1.75, coverage=0.42, sharpness=3.2,
        opacity=0.45, lit_col=(0.24, 0.36, 0.32), shadow_col=(0.05, 0.07, 0.08),
        rim_col=(0.40, 0.64, 0.54), warp_amt=0.55, stretch=(1.4, 0.9),
        min_elev_deg=1.0, fade_elev_deg=12.0, octaves=4,
    )

    # Jagged obsidian basalt ridges & distant Trayus angular monolith spires along the horizon
    p1d = phi[0]
    crags = 2.2 + ridged_3d(np.cos(p1d) * 3.2, np.sin(p1d) * 3.2, np.zeros_like(p1d), 953, octaves=5) * 7.8
    img = composite_horizon_range(
        img, elev, phi, crags,
        base_col=(0.06, 0.08, 0.09), haze_col=(0.13, 0.19, 0.18),
        haze_mix=0.42, sun_dir=sun, sun_lit_col=(0.20, 0.32, 0.28),
        edge_soft_deg=0.16, ridge_detail_seed=967,
    )

    img = apply_subhorizon_fog_skirt(img, elev, fog, start_deg=-1.5, full_deg=-11.0)
    return finalize_and_save(img, "pr_sky_malachor.png")


# ---------------------------------------------------------------------------
# 9. PERAGUS ASTEROID FIELD (`pr_sky_void_peragus.png` for `104per` & `106per`)
# ---------------------------------------------------------------------------

def _render_asteroid_belt(
    img: np.ndarray,
    elev_deg: np.ndarray,
    az_deg: np.ndarray,
    sun_dir: np.ndarray,
    dx: np.ndarray,
    dy: np.ndarray,
    dz: np.ndarray,
    *,
    seed: int,
    belt_center_az: float,
    belt_center_el: float,
    count: int = 42,
    spread_az: float = 150.0,
    spread_el: float = 34.0,
) -> np.ndarray:
    """Renders crisp distant far-field Peragus asteroid-belt rock shards (kept deliberately small
    and razor-sharp so real foreground 3D KOTOR II asteroid meshes take center stage)."""
    rng = np.random.default_rng(seed)
    out = img.copy()
    for i in range(count):
        caz = (belt_center_az + float(rng.normal(0.0, spread_az * 0.45))) % 360.0
        cel = float(np.clip(belt_center_el + rng.normal(0.0, spread_el * 0.42), -58.0, 58.0))
        # Distant belt micro-shards (0.18..0.68 deg) — never giant blurry grey foreground blobs!
        rad = float(rng.uniform(0.18, 0.68))
        aspect = float(rng.uniform(0.55, 1.45))
        tilt = float(rng.uniform(0.0, math.pi))

        daz = ((az_deg - caz + 180.0) % 360.0) - 180.0
        delv = elev_deg - cel
        cos_c = max(math.cos(math.radians(cel)), 0.25)
        box = (np.abs(daz * cos_c) < rad * 2.0) & (np.abs(delv) < rad * 2.0)
        if not np.any(box):
            continue
        bx = daz[box] * cos_c
        by = delv[box]
        ct, st = math.cos(tilt), math.sin(tilt)
        lx = (bx * ct - by * st) / rad
        ly = (bx * st + by * ct) / (rad * aspect)
        r = np.sqrt(lx * lx + ly * ly)
        ang = np.arctan2(ly, lx)
        # Sharp faceted angular rock silhouette
        jag = (
            0.18 * np.sin(ang * 3.0 + i * 1.7)
            + 0.13 * np.cos(ang * 5.0 - i * 2.3)
            + 0.08 * np.sin(ang * 7.0 + i * 0.9)
        )
        edge = (1.0 + jag) - r
        mask = _smoothstep(0.0, 0.06, edge)
        if not np.any(mask > 0.01):
            continue

        nz_a = np.sqrt(np.maximum(1.0 - np.minimum(r * 0.88, 0.99) ** 2, 0.01))
        n_tex = fbm_3d(lx * 4.5 + i, ly * 4.5 - i, nz_a * 4.5, seed + i * 17, octaves=3)
        lit_side = np.clip(lx * 0.65 + ly * 0.45 + nz_a * 0.25, 0.0, 1.0)
        base_rock = np.array([0.045, 0.048, 0.056], dtype=np.float32) * (0.55 + 0.9 * n_tex[:, None])
        sun_rim = np.array([0.38, 0.34, 0.30], dtype=np.float32) * (lit_side ** 2.2)[:, None] * 0.55

        col = base_rock + sun_rim
        out[box] = out[box] * (1.0 - mask[:, None]) + col * mask[:, None]
    return out


def _peragus_planet_surf(lx, ly, lz, ndotl, cos_view):
    rock = fbm_3d(lx * 3.8 + 0.5, ly * 3.8 - 1.2, lz * 3.8, 104, octaves=5)
    # Deep glowing molten peragian tectonic fractures ripping across the shattered planetoid!
    fissure1 = ridged_3d(lx * 2.6 + 1.1, ly * 2.6 - 0.7, lz * 2.6 + 0.4, 108, octaves=5)
    fissure2 = ridged_3d(lx * 5.2 - 0.8, ly * 5.2 + 2.1, lz * 5.2, 112, octaves=4)

    char_rock = np.array([0.11, 0.10, 0.10], dtype=np.float32)
    rust_rock = np.array([0.28, 0.21, 0.17], dtype=np.float32)
    base = char_rock * (1.0 - rock[:, None]) + rust_rock * rock[:, None]

    # Sharp incandescent magma canyons glowing from inside the cracked crust (visible even on dark side!)
    crack_major = _smoothstep(0.76, 0.92, fissure1)
    crack_hot = _smoothstep(0.86, 0.96, fissure1)
    crack_minor = _smoothstep(0.83, 0.94, fissure2) * 0.55
    glow_m = np.clip(crack_major + crack_minor, 0.0, 1.0)

    emissive = (
        np.array([0.92, 0.30, 0.05], dtype=np.float32) * glow_m[:, None] * 0.95
        + np.array([1.00, 0.78, 0.30], dtype=np.float32) * crack_hot[:, None] * 0.95
    )
    return base, emissive


def build_peragus_void() -> Path:
    dx, dy, dz, elev, phi = VOID_GRID
    # Matches `104per` sun_direction
    sun = _norm((0.641, -0.421, 0.641))

    # Deep pitch-black Star Wars outer-rim vacuum with faint peragian amber-slate nebula wisps
    neb1 = fbm_3d(dx * 2.4 + 0.7, dy * 2.4 - 1.3, dz * 2.4, 101, octaves=5)
    neb2 = fbm_3d(dx * 4.0 - 2.1, dy * 4.0 + 0.9, dz * 4.0, 103, octaves=4)
    img = np.full((H, W, 3), np.array([0.008, 0.011, 0.018], dtype=np.float32), dtype=np.float32)
    # Subtle dusty Galactic Rim milky band + faint warm amber peragian dust cloud around the shattered belt
    gal_band = np.exp(-((dz * 0.8 + dx * 0.45 - 0.1) / 0.32) ** 2)
    img += np.array([0.04, 0.05, 0.08], dtype=np.float32) * (gal_band * np.clip(neb1 - 0.35, 0.0, 1.0))[:, :, None]
    amber_wisp = np.clip(neb1 * neb2 - 0.24, 0.0, 1.0) * _smoothstep(-45.0, 10.0, np.degrees(elev)) * _smoothstep(55.0, 10.0, np.degrees(elev))
    img += np.array([0.32, 0.16, 0.06], dtype=np.float32) * (amber_wisp * 0.85)[:, :, None]

    # Razor-sharp Star Wars starfield across full 360x180 sphere!
    img = render_starfield(img, dx, dy, dz, seed=105, density_scale=1.35, brightness=1.05)

    # SHOWSTOPPER CANON LANDMARK: FRACTURED MOLTEN PERAGUS II!
    # Placed at azimuth 260 deg, elev +12 deg (straight ahead of `104per` entry facing 270 deg!)
    img = render_celestial_sphere(
        img, dx, dy, dz,
        center_az_deg=260.0, center_elev_deg=12.0, angular_radius_deg=13.5,
        sun_dir=sun, surface_fn=_peragus_planet_surf,
        atmo_rim_col=(0.92, 0.44, 0.14), atmo_rim_strength=0.48,
        sky_veil=0.0, ambient_dark_boost=0.02,
    )

    # Craggy Peragus asteroid debris field encircling the shattered world
    img = _render_asteroid_belt(
        img, np.degrees(elev), np.degrees(phi), sun, dx, dy, dz,
        seed=119, belt_center_az=260.0, belt_center_el=8.0, count=52,
        spread_az=165.0, spread_el=36.0,
    )

    # Stark distant Peragus-system star flare
    img = add_sun_and_scattering(
        img, dx, dy, dz, sun,
        halo_col=(0.76, 0.82, 0.94),
        disc_col=(1.00, 0.97, 0.90),
        halo_strength=0.14,
        mie_strength=0.20,
        disc_deg=1.0,
        disc_strength=0.92,
        horizon_warm_boost=0.0,
    )

    return finalize_and_save(img, "pr_sky_void_peragus.png")


# ---------------------------------------------------------------------------
# 10. EBON HAWK HULL DEEP SPACE (`pr_sky_ebon_void.png` for `002ebo`)
# ---------------------------------------------------------------------------

def build_ebon_void() -> Path:
    dx, dy, dz, elev, phi = VOID_GRID
    # Matches `002ebo` sun_direction
    sun = _norm((0.620, -0.440, 0.650))

    # Crisp dark Star Wars deep space (NO murky fog soup!)
    neb = fbm_3d(dx * 2.1 - 1.2, dy * 2.1 + 0.8, dz * 2.1, 22, octaves=5)
    img = np.full((H, W, 3), np.array([0.006, 0.009, 0.016], dtype=np.float32), dtype=np.float32)
    gal = np.exp(-((dz * 0.72 - dy * 0.50 + 0.08) / 0.28) ** 2)
    img += np.array([0.045, 0.060, 0.095], dtype=np.float32) * (gal * np.clip(neb - 0.36, 0.0, 1.0))[:, :, None]

    # Subtle glowing amber peragian dust halo in the distance toward Peragus II (azimuth 146 deg)
    p_dir = _norm((-0.79, 0.53, 0.30))
    p_glow = np.maximum(dx * p_dir[0] + dy * p_dir[1] + dz * p_dir[2], 0.0) ** 7.0
    img += np.array([0.28, 0.14, 0.05], dtype=np.float32) * (p_glow * np.clip(neb, 0.2, 1.0) * 0.75)[:, :, None]

    # Ultra-crisp pinpoint Star Wars starfield across full 360x180 sphere!
    img = render_starfield(img, dx, dy, dz, seed=25, density_scale=1.45, brightness=1.10)

    # Fractured Peragus II glowing in the distance as the crippled Ebon Hawk drifts into the field!
    # Placed at azimuth 148 deg, elev +17 deg — right in `002ebo`'s opening view (facing 146 deg)!
    img = render_celestial_sphere(
        img, dx, dy, dz,
        center_az_deg=148.0, center_elev_deg=17.0, angular_radius_deg=8.2,
        sun_dir=sun, surface_fn=_peragus_planet_surf,
        atmo_rim_col=(0.94, 0.46, 0.15), atmo_rim_strength=0.45,
        sky_veil=0.0, ambient_dark_boost=0.015,
    )

    # Distant drifting Peragus asteroid belt framing the approach
    img = _render_asteroid_belt(
        img, np.degrees(elev), np.degrees(phi), sun, dx, dy, dz,
        seed=29, belt_center_az=148.0, belt_center_el=12.0, count=38,
        spread_az=140.0, spread_el=32.0,
    )

    # Crisp cold Peragus-system distant star casting hull rim shadows
    img = add_sun_and_scattering(
        img, dx, dy, dz, sun,
        halo_col=(0.66, 0.78, 0.96),
        disc_col=(0.98, 0.99, 1.00),
        halo_strength=0.14,
        mie_strength=0.18,
        disc_deg=0.9,
        disc_strength=0.92,
        horizon_warm_boost=0.0,
    )

    return finalize_and_save(img, "pr_sky_ebon_void.png")


# ---------------------------------------------------------------------------
# 11. CORUSCANT JEDI TEMPLE — Golden-Hour Ecumenopolis (`pr_sky_coruscant.png`)
# ---------------------------------------------------------------------------

def build_coruscant() -> Path:
    dx, dy, dz, elev, phi = PLANET_GRID
    # Matches `950cor` late-afternoon golden sun
    sun = _norm((0.55, -0.62, 0.56))
    fog = (0.48, 0.40, 0.32)

    img = sky_gradient(
        elev,
        [
            (-18.0, fog),
            (-2.0, (0.64, 0.48, 0.34)),
            (4.0, (0.90, 0.68, 0.42)),
            (14.0, (0.78, 0.62, 0.48)),
            (30.0, (0.42, 0.48, 0.62)),
            (58.0, (0.20, 0.32, 0.52)),
            (90.0, (0.14, 0.24, 0.44)),
        ],
    )

    img = add_sun_and_scattering(
        img, dx, dy, dz, sun,
        halo_col=(1.00, 0.76, 0.42),
        disc_col=(1.00, 0.94, 0.78),
        halo_strength=0.42,
        mie_strength=0.38,
        disc_deg=1.6,
        disc_strength=0.90,
        horizon_warm_boost=0.32,
    )

    img = render_cloud_layer(
        img, dx, dy, dz, sun,
        seed=950, altitude=1.6, scale=1.5, coverage=0.42, sharpness=2.8,
        opacity=0.52, lit_col=(0.98, 0.85, 0.64), shadow_col=(0.46, 0.44, 0.50),
        rim_col=(1.00, 0.86, 0.54), warp_amt=0.50, stretch=(1.5, 0.85),
        min_elev_deg=6.0, fade_elev_deg=20.0, octaves=4,
    )

    # 3 dense continuous wall-to-wall layers of golden-hour Coruscant Old Republic skyscrapers & spires!
    rng = np.random.default_rng(955)
    layers = [
        (120, (3.2, 12.2), (0.50, 0.42, 0.36), (0.76, 0.60, 0.44), 0.62, (0.86, 0.66, 0.42), 2.2),
        (105, (2.2, 9.6), (0.34, 0.30, 0.28), (0.60, 0.48, 0.36), 0.44, (0.76, 0.56, 0.34), 1.4),
        (95, (1.4, 7.2), (0.22, 0.20, 0.21), (0.48, 0.38, 0.30), 0.26, (0.64, 0.46, 0.28), 0.8),
    ]
    for count, (h_lo, h_hi), bcol, hcol, hmix, slit, base_deck in layers:
        prof = np.full(W, base_deck, dtype=np.float32)
        for _ in range(count):
            cx = int(rng.integers(0, W))
            hw = int(rng.integers(14, 42))
            th = float(rng.uniform(h_lo, h_hi))
            idx = (np.arange(cx - hw, cx + hw + 1) % W)
            t_x = np.abs(np.arange(-hw, hw + 1, dtype=np.float32)) / max(hw, 1)
            # Tapered Old Republic Coruscant tower + stepped crown + slender spire
            body = np.where(t_x < 0.78, th * 0.86, th * 0.86 * np.clip((1.0 - t_x) / 0.22, 0.0, 1.0))
            crown = np.where(t_x < 0.38, th, body)
            spire = th * 1.15 * np.exp(-((t_x / 0.08) ** 2))
            prof[idx] = np.maximum(prof[idx], np.maximum(crown, spire))
        img = composite_horizon_range(
            img, elev, phi, prof,
            base_col=bcol, haze_col=hcol, haze_mix=hmix,
            sun_dir=sun, sun_lit_col=slit, edge_soft_deg=0.10,
        )

    # Subtle distant Coruscant golden skylane traffic ribbons weaving between mid-height towers
    elev_deg = np.degrees(elev)
    for lane_el, amp_el, freq_el, col_t in [
        (3.2, 0.45, 3.0, (0.98, 0.82, 0.48)),
        (5.4, 0.55, 2.0, (0.94, 0.44, 0.26)),
        (1.9, 0.30, 4.0, (0.98, 0.86, 0.56)),
    ]:
        y_wave = lane_el + amp_el * np.sin(phi[0] * freq_el + lane_el)
        band = np.exp(-((elev_deg - y_wave[None, :]) / 0.14) ** 2)
        dashes = np.clip(np.sin(phi[0] * 64.0 + lane_el * 7.0) * 0.5 + 0.5, 0.0, 1.0) ** 3.0
        img += np.array(col_t, dtype=np.float32) * (band * dashes[None, :] * 0.28)[:, :, None]

    img = apply_subhorizon_fog_skirt(img, elev, fog, start_deg=-1.5, full_deg=-11.0)
    return finalize_and_save(img, "pr_sky_coruscant.png")


# ---------------------------------------------------------------------------
# Entry Point — Parallel Generation of All 11 Per-Planet Panoramas
# ---------------------------------------------------------------------------

BUILDERS: list[tuple[str, Callable[[], Path]]] = [
    ("dantooine_golden", build_dantooine),
    ("telos_orbital", build_telos),
    ("telos_polar", build_telos_polar),
    ("telos_citadel", build_telos_citadel),
    ("dxun_storm", build_dxun),
    ("onderon_dusk", build_onderon),
    ("korriban_crimson", build_korriban),
    ("malachor_tempest", build_malachor),
    ("peragus_void", build_peragus_void),
    ("ebon_void", build_ebon_void),
    ("coruscant_golden", build_coruscant),
]


def main() -> int:
    import sys

    TEX_DIR.mkdir(parents=True, exist_ok=True)
    only = {a.strip().lower() for a in sys.argv[1:] if a.strip() and not a.startswith("-")}
    selected = [(n, fn) for (n, fn) in BUILDERS if not only or n in only]
    t0 = time.perf_counter()
    print(f"Generating {len(selected)} clean-room 3951 BBY panoramic skies ({W}x{H}) into {TEX_DIR}...")

    def _run(item: tuple[str, Callable[[], Path]]) -> tuple[str, Path, float]:
        name, fn = item
        ts = time.perf_counter()
        out = fn()
        return name, out, time.perf_counter() - ts

    with ThreadPoolExecutor(max_workers=8) as pool:
        for name, out, dt in pool.map(_run, selected):
            kb = out.stat().st_size / 1024.0
            print(f"  [OK] {name:18s} -> {out.name:28s} ({kb:7.1f} KB, {dt:.2f}s)")

    # Remove obsolete blurry 4-band pr_sky_horizons.png if present
    legacy = TEX_DIR / "pr_sky_horizons.png"
    if legacy.exists():
        legacy.unlink()
        print(f"  [RM] Removed obsolete {legacy.name}")

    print(f"Done in {time.perf_counter() - t0:.2f}s.")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
