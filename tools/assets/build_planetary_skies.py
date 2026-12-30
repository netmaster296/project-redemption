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
W_HI = 4096
H_HI = 2048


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

def make_direction_grid(
    min_elev_deg: float = -18.0,
    max_elev_deg: float = 90.0,
    w: int = W,
    h: int = H,
):
    u = (np.arange(w, dtype=np.float32) + 0.5) / w
    v = (np.arange(h, dtype=np.float32) + 0.5) / h
    phi = u * (2.0 * math.pi)
    elev = np.radians(max_elev_deg * (1.0 - v) + min_elev_deg * v)

    cos_e = np.cos(elev)[:, None]
    sin_e = np.sin(elev)[:, None]
    cos_p = np.cos(phi)[None, :]
    sin_p = np.sin(phi)[None, :]

    dx = cos_e * cos_p
    dy = cos_e * sin_p
    dz = np.broadcast_to(sin_e, (h, w)).copy()
    elev_2d = np.broadcast_to(elev[:, None], (h, w))
    phi_2d = np.broadcast_to(phi[None, :], (h, w))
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
    h, w = elev.shape
    elev_deg = np.degrees(elev)
    out = np.zeros((h, w, 3), dtype=np.float32)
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
    halo_width = math.radians(min(angular_radius_deg * 0.14, 2.2))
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
    h, w = img.shape[:2]
    min_g = float(elev_deg_row[-1])
    max_g = float(elev_deg_row[0])
    px_per_deg_x = w / 360.0
    px_per_deg_y = h / (max_g - min_g)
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

        xs = (phi_rnd / (2.0 * math.pi)) * w
        ys = ((max_g - el_deg) / (max_g - min_g)) * h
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
            y_hi = min(h, cy + rad_y + 1)
            yy = np.arange(y_lo, y_hi, dtype=np.float32)[:, None]
            xx_off_1d = np.arange(-rad_x, rad_x + 1, dtype=np.int32)
            xx_idx = (cx + xx_off_1d) % w
            dy_p = (yy - y0) / sigma
            dx_p = ((cx + xx_off_1d.astype(np.float32))[None, :] - x0) / sig_x
            w_g = np.exp(-0.5 * (dx_p * dx_p + dy_p * dy_p)) * mag
            # Subtle 4-point diffraction glint on the brightest hero stars
            if sigma > 1.4 and mag > 0.95:
                spike = np.exp(-np.abs(dy_p) * 3.5 - np.abs(dx_p) * 0.7) * 0.25 + np.exp(-np.abs(dx_p) * 3.5 - np.abs(dy_p) * 0.7) * 0.25
                w_g = np.maximum(w_g, spike * mag)
            out[y_lo:y_hi, xx_idx, :] += w_g[:, :, None] * col[None, None, :]

    return out


def render_pinpoint_starfield(
    img: np.ndarray,
    dx: np.ndarray,
    dy: np.ndarray,
    dz: np.ndarray,
    *,
    seed: int = 205,
    density_scale: float = 1.0,
    brightness: float = 1.0,
    galactic_normal: tuple[float, float, float] = (0.42, -0.52, 0.74),
) -> np.ndarray:
    """IMAX Star Wars razor-sharp pinpoint starfield for 4K (4096x2048) full-sphere domes.

    Uses tight sub-pixel/1-pixel stellar cores (ZERO giant blurry cotton-ball blobs!),
    authentic O/B/A/F/G/K blackbody star tints, subtle Galactic Rim clustering, and exact
    3D spherical angular distance near the zenith/nadir poles (zero polar pinching/seams).
    """
    rng = np.random.default_rng(seed)
    h, w = img.shape[:2]
    out = img.copy()

    # Exact equirectangular angular scale (1:1 for 4096x2048!)
    px_per_deg_x = w / 360.0
    px_per_deg_y = h / 180.0
    aspect_xy = px_per_deg_x / px_per_deg_y

    # Authentic astronomical blackbody color palette (weighted toward crisp blue-white & white)
    palette = np.array(
        [
            [0.68, 0.82, 1.00],  # O/B blue-white
            [0.80, 0.89, 1.00],  # B/A ice-white
            [0.95, 0.97, 1.00],  # A pure white
            [1.00, 0.99, 0.95],  # F crisp ivory
            [1.00, 0.94, 0.82],  # G pale solar cream
            [1.00, 0.85, 0.66],  # K warm gold-amber
        ],
        dtype=np.float32,
    )
    palette_probs = np.array([0.14, 0.24, 0.28, 0.18, 0.11, 0.05], dtype=np.float64)

    g_n = _norm(galactic_normal)

    # 1. Ultra-fine unresolved micro-starlight dust along the Galactic Rim band (1-pixel sparkle)
    gal_lat = np.abs(dx * g_n[0] + dy * g_n[1] + dz * g_n[2])
    gal_band = np.exp(-((gal_lat) / 0.24) ** 2)
    dust_rng = rng.random((h, w), dtype=np.float32)
    dust_hit = (dust_rng > (0.9945 - 0.0115 * gal_band)).astype(np.float32)
    dust_val = dust_hit * rng.uniform(0.05, 0.22, (h, w)).astype(np.float32) * brightness
    out += dust_val[:, :, None] * np.array([0.78, 0.86, 0.98], dtype=np.float32)

    # 2. Four razor-sharp pinpoint magnitude tiers (sigma <= 0.56 texels at 4096x2048 -> 1-2px on screen!)
    tiers = [
        (int(26000 * density_scale), 0.14, 0.38, 0.29, False),  # Mag 5-6 faint dust pinpoints
        (int(5800 * density_scale),  0.38, 0.72, 0.38, False),  # Mag 3-4 crisp field stars
        (int(620 * density_scale),   0.74, 1.02, 0.48, False),  # Mag 1-2 bright jewel stars
        (int(44 * density_scale),    0.92, 1.12, 0.55, True),   # Mag 0 rare hero stars w/ hairline glint
    ]

    for count, b_min, b_max, sigma, has_glint in tiers:
        if count <= 0:
            continue
        # Mix 65% uniform sphere + 35% softly concentrated along the Galactic Rim band
        n_uni = int(count * 0.65)
        n_gal = count - n_uni

        u_uni = rng.uniform(-1.0, 1.0, n_uni)
        phi_uni = rng.uniform(0.0, 2.0 * math.pi, n_uni)
        el_uni = np.arcsin(u_uni)
        sx_u = np.cos(el_uni) * np.cos(phi_uni)
        sy_u = np.cos(el_uni) * np.sin(phi_uni)
        sz_u = u_uni

        # Galactic-band stars sampled in orthonormal basis around g_n
        u_ax = _norm((g_n[1], -g_n[0], 0.0))
        v_ax = np.cross(g_n, u_ax)
        g_az = rng.uniform(0.0, 2.0 * math.pi, n_gal)
        g_lat = np.clip(rng.normal(0.0, 0.21, n_gal), -1.35, 1.35)
        cg, sg = np.cos(g_lat), np.sin(g_lat)
        ca, sa = np.cos(g_az), np.sin(g_az)
        sx_g = cg * (ca * u_ax[0] + sa * v_ax[0]) + sg * g_n[0]
        sy_g = cg * (ca * u_ax[1] + sa * v_ax[1]) + sg * g_n[1]
        sz_g = cg * (ca * u_ax[2] + sa * v_ax[2]) + sg * g_n[2]

        sx = np.concatenate([sx_u, sx_g]).astype(np.float32)
        sy = np.concatenate([sy_u, sy_g]).astype(np.float32)
        sz = np.clip(np.concatenate([sz_u, sz_g]).astype(np.float32), -1.0, 1.0)

        el_rad = np.arcsin(sz)
        el_deg = np.degrees(el_rad)
        phi_rad = np.mod(np.arctan2(sy, sx), 2.0 * math.pi)

        xs = (phi_rad / (2.0 * math.pi)) * w - 0.5
        ys = ((90.0 - el_deg) / 180.0) * h - 0.5
        # Power-law magnitude distribution (more dimmer stars than bright stars inside each tier)
        mags = (b_min + (b_max - b_min) * (rng.random(count) ** 1.65)) * brightness
        cols = palette[rng.choice(len(palette), size=count, p=palette_probs)]

        # Split equatorial/mid-latitude (fast exact tangent-plane stamp) vs polar cap (exact 3D dot product)
        polar_mask = np.abs(el_deg) > 68.0
        sigma_rad = math.radians(sigma / px_per_deg_y)

        # Fast path for |elev| <= 68 deg (93% of sphere)
        eq_idx = np.where(~polar_mask)[0]
        rad_y = max(1, int(math.ceil(sigma * 3.0))) + (2 if has_glint else 0)
        for idx in eq_idx:
            x0 = float(xs[idx])
            y0 = float(ys[idx])
            mag = float(mags[idx])
            col = cols[idx]
            ce = max(math.cos(float(el_rad[idx])), 0.25)
            sig_x = (sigma * aspect_xy) / ce
            rad_x = max(1, int(math.ceil(sig_x * 3.0))) + (3 if has_glint else 0)
            cx = int(round(x0))
            cy = int(round(y0))
            y_lo = max(0, cy - rad_y)
            y_hi = min(h, cy + rad_y + 1)
            yy = np.arange(y_lo, y_hi, dtype=np.float32)[:, None]
            xx_off = np.arange(-rad_x, rad_x + 1, dtype=np.int32)
            xx_i = (cx + xx_off) % w
            dy_p = (yy - y0) / sigma
            dx_p = ((cx + xx_off.astype(np.float32))[None, :] - x0) / sig_x
            r2 = dx_p * dx_p + dy_p * dy_p
            # Sharp Lorentzian-Gaussian pinpoint core (crisp bright center, zero muddy halo!)
            w_g = np.exp(-0.62 * r2) * mag
            if has_glint:
                spike = (
                    np.exp(-np.abs(dy_p) * 3.8 - np.abs(dx_p) * 0.85)
                    + np.exp(-np.abs(dx_p) * 3.8 - np.abs(dy_p) * 0.85)
                ) * 0.22
                w_g = np.maximum(w_g, spike * mag)
            out[y_lo:y_hi, xx_i, :] += w_g[:, :, None] * col[None, None, :]

        # Exact 3D angular-distance path for polar caps (|elev| > 68 deg -> ZERO polar stretching/seams!)
        pol_idx = np.where(polar_mask)[0]
        if len(pol_idx) > 0:
            inv_sig2 = 0.62 / (sigma_rad * sigma_rad)
            for idx in pol_idx:
                y0 = float(ys[idx])
                cy = int(round(y0))
                ry = max(2, int(math.ceil(sigma * 3.5)))
                y_lo = max(0, cy - ry)
                y_hi = min(h, cy + ry + 1)
                dot_s = np.clip(
                    dx[y_lo:y_hi] * sx[idx] + dy[y_lo:y_hi] * sy[idx] + dz[y_lo:y_hi] * sz[idx],
                    -1.0,
                    1.0,
                )
                # Fast small-angle squared angular distance: 2 * (1 - dot) == theta^2
                ang2 = np.maximum(2.0 * (1.0 - dot_s), 0.0)
                w_g = np.exp(-ang2 * inv_sig2) * float(mags[idx])
                # Skip tiny contributions
                mask = w_g > 1e-3
                if np.any(mask):
                    out[y_lo:y_hi][mask] += w_g[mask][:, None] * cols[idx][None, :]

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
    alpine_snow: bool = False,
) -> np.ndarray:
    """Composites a crisp, anti-aliased 360-degree terrain/city horizon silhouette layer."""
    h, w = img.shape[:2]
    elev_deg = np.degrees(elev)
    h_2d = height_deg_1d[None, :]
    mask = _smoothstep(h_2d + edge_soft_deg, h_2d - edge_soft_deg, elev_deg)

    # Vertical depth shading inside the ridge (fades subtly into valley mist near 0 deg)
    rel_h = np.clip((h_2d - elev_deg) / np.maximum(h_2d + 6.0, 1.0), 0.0, 1.0)
    bc = np.array(base_col, dtype=np.float32)
    hc = np.array(haze_col, dtype=np.float32)

    col = np.broadcast_to(bc, (h, w, 3)).copy()

    # Smooth horizontal derivative scaled to deg-per-deg (resolution-independent!)
    step_px = max(1, w // 768)
    dh = (np.roll(height_deg_1d, -step_px) - np.roll(height_deg_1d, step_px)) / (2.0 * step_px * 360.0 / w)

    # Slope-based sunlit ridge shading using true angular slope along azimuth
    if sun_dir is not None and sun_lit_col is not None:
        tx = -np.sin(phi[0])
        ty = np.cos(phi[0])
        sun_az_dot = tx * sun_dir[0] + ty * sun_dir[1]
        slc = np.array(sun_lit_col, dtype=np.float32)
        if alpine_snow:
            # For alpine snow peaks, NEVER broadcast jagged 1D `dh` vertically down the face
            # (that creates artificial vertical barcode stripes!). Smooth `dh` over a wide macro
            # window (~6 deg) and restrict it to a delicate sunlit summit-cornice rim; full 3D
            # mountain-face shading is computed below from true 2D oblique ridge normals!
            win = max(5, w // 64) | 1
            pad = win // 2
            h_pad = np.concatenate([height_deg_1d[-pad:], height_deg_1d, height_deg_1d[:pad]])
            h_smooth = np.convolve(h_pad, np.ones(win, dtype=np.float32) / win, mode="valid")
            dh_s = (np.roll(h_smooth, -step_px) - np.roll(h_smooth, step_px)) / (2.0 * step_px * 360.0 / w)
            cornice_sun = np.clip(dh_s * sun_az_dot * 1.4 + 0.38, 0.0, 1.0)
            cornice_rim = _smoothstep(0.18, 0.0, rel_h)
            mix_amt = (cornice_sun[None, :] * cornice_rim * 0.42)[:, :, None]
            col = col * (1.0 - mix_amt) + slc * mix_amt
        else:
            sun_face = np.clip(dh * sun_az_dot * 2.2 + 0.36, 0.0, 1.0)
            crest = _smoothstep(0.48, 0.0, rel_h)
            mix_amt = (sun_face[None, :] * crest * 0.55)[:, :, None]
            col = col * (1.0 - mix_amt) + slc * mix_amt

    if ridge_detail_seed is not None:
        # True 2D oblique-faceted ridge & spur relief (evaluated ONLY on visible ridge band!)
        max_h_deg = float(height_deg_1d.max()) + edge_soft_deg + 0.5
        y_active = np.where(elev_deg[:, 0] <= max_h_deg)[0]
        if len(y_active) > 0:
            y0_a, y1_a = int(y_active[0]), int(y_active[-1]) + 1
            p_sub = phi[y0_a:y1_a]
            e_sub = elev_deg[y0_a:y1_a]
            rh_sub = rel_h[y0_a:y1_a]
            # Oblique 2D mountain-face spur heightfield (diagonal rock arêtes & snow bowls — ZERO vertical stripes!)
            cx_s = np.cos(p_sub) * 4.6 + e_sub * 0.24
            cy_s = np.sin(p_sub) * 4.6 - e_sub * 0.20
            cz_s = e_sub * 0.72
            spur = fbm_3d(cx_s, cy_s, cz_s, ridge_detail_seed, octaves=4)
            macro = fbm_3d(np.cos(p_sub) * 2.2 - e_sub * 0.16, np.sin(p_sub) * 2.2 + e_sub * 0.14, e_sub * 0.40, ridge_detail_seed + 11, octaves=3)
            depth_fade = _smoothstep(0.94, 0.06, rh_sub)
            if alpine_snow and sun_lit_col is not None and sun_dir is not None:
                # Compute true 2D oblique directional facet lighting from the continuous 2D heightfield!
                face_h = macro * 0.58 + spur * 0.42
                df_daz = (np.roll(face_h, -step_px, axis=1) - np.roll(face_h, step_px, axis=1)) / (2.0 * step_px * 360.0 / w)
                df_del = np.zeros_like(face_h)
                if face_h.shape[0] > 2:
                    deg_dy = max(abs(float(e_sub[1, 0] - e_sub[0, 0])), 1e-4)
                    df_del[1:-1] = (face_h[:-2] - face_h[2:]) / (2.0 * deg_dy)
                tx_2d = -np.sin(p_sub)
                ty_2d = np.cos(p_sub)
                sun_t = tx_2d * sun_dir[0] + ty_2d * sun_dir[1]
                # Directional 3D facet normal dot sun (smooth, diagonal sunlit snow slopes vs glacial shadow slopes!)
                facet_lit = np.clip(0.42 + df_daz * sun_t * 14.0 + df_del * float(sun_dir[2]) * 2.6, 0.0, 1.0)
                slc = np.array(sun_lit_col, dtype=np.float32)
                shadow_col = bc * 0.78
                # Blend smoothly from shadowed glacial blue-slate to sunlit alpine snow-white
                snow_t = facet_lit * _smoothstep(0.88, 0.04, rh_sub)
                gully_t = np.clip((0.46 - face_h) * 1.6, 0.0, 1.0) * depth_fade * 0.24
                sub_col = col[y0_a:y1_a]
                sub_col = sub_col * (1.0 - (snow_t * 0.58)[:, :, None]) + slc * (snow_t * 0.58)[:, :, None]
                sub_col = sub_col * (1.0 - gully_t[:, :, None]) + shadow_col * gully_t[:, :, None]
                col[y0_a:y1_a] = sub_col
            else:
                fine = fbm_3d(cx_s * 2.3 + 1.4, cy_s * 2.3 - 0.9, cz_s * 2.1, ridge_detail_seed + 17, octaves=3)
                slope_shade = 0.88 + 0.20 * (spur * 0.65 + fine * 0.35) * depth_fade
                col[y0_a:y1_a] *= slope_shade[:, :, None]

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
# 2. TELOS RESTORATION ZONE — Crisp 4K Coastal Sky + Citadel Ring (`pr_sky_telos.png`)
# ---------------------------------------------------------------------------

def build_telos() -> Path:
    dx, dy, dz, elev, phi = make_direction_grid(-18.0, 90.0, W_HI, H_HI)
    h, w = elev.shape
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
        disc_deg=1.4,
        disc_strength=0.88,
        horizon_warm_boost=0.16,
    )

    # ICONIC 3951 BBY LANDMARK: Citadel Station's colossal modular orbital ring sweeping overhead!
    img = render_orbital_ring(
        img, dx, dy, dz, sun,
        normal_vec=(-0.56, -0.46, 0.69),
        center_shift=(0.0, 0.0, -0.22),
        ring_col=(0.68, 0.77, 0.85),
        highlight_col=(0.98, 0.96, 0.88),
        band_half_width=0.013,
        opacity=0.80,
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

    hub_wave = np.clip(np.cos(ring_ang * 14.0 + 0.25), 0.0, 1.0)
    major_hub = (hub_wave ** 16.0) * _smoothstep(0.028, 0.012, np.abs(signed_d))
    ventral_pylon = (hub_wave ** 42.0) * _smoothstep(-0.044, -0.024, signed_d) * _smoothstep(0.002, -0.008, signed_d)
    biodome_pod = (np.clip(np.cos(ring_ang * 14.0 + 0.25 + math.pi), 0.0, 1.0) ** 28.0) * np.exp(-((signed_d - 0.010) / 0.007) ** 2)
    truss_ribs = (np.clip(np.cos(ring_ang * 96.0), 0.0, 1.0) ** 8.0) * np.exp(-(signed_d / 0.009) ** 2) * 0.42

    sun_lit_r = np.clip(dx * sun[0] + dy * sun[1] + dz * sun[2], 0.0, 1.0)
    hull_shadow = np.array([0.46, 0.58, 0.70], dtype=np.float32)
    hull_sun = np.array([0.88, 0.91, 0.90], dtype=np.float32)
    dome_col = np.array([0.52, 0.76, 0.74], dtype=np.float32)
    top_rim = _smoothstep(-0.012, 0.012, signed_d)
    struct_col = hull_shadow * (1.0 - (top_rim * 0.65 + sun_lit_r * 0.25)[:, :, None]) + hull_sun * (top_rim * 0.65 + sun_lit_r * 0.25)[:, :, None]
    struct_a = np.clip((major_hub * 0.78 + ventral_pylon * 0.62 + truss_ribs) * above_ring * 0.76, 0.0, 0.84)
    img = img * (1.0 - struct_a[:, :, None]) + struct_col * struct_a[:, :, None]
    dome_a = np.clip(biodome_pod * above_ring * 0.72, 0.0, 0.78)
    img = img * (1.0 - dome_a[:, :, None]) + dome_col * dome_a[:, :, None]

    # Subtle descending orbital shuttle contrails departing directly FROM Citadel Station's orbital
    # ring arc toward the Restoration Zone horizon — evaluated analytically for silky-smooth arcs!
    def ring_elev_at_az(az_deg: float) -> float:
        ar = math.radians(az_deg)
        ca, sa = math.cos(ar), math.sin(ar)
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
        (16.0, 14.0, 12.5, 2.4, 0.26),
        (46.0, 13.0, 11.0, -2.2, 0.23),
        (78.0, 11.5, 9.5, 1.8, 0.19),
        (332.0, 15.0, 10.5, -2.4, 0.20),
    ]:
        el_start = ring_elev_at_az(az_start)
        n_seg = 28
        ts = np.linspace(0.0, 1.0, n_seg + 1, dtype=np.float32)
        az_pts = az_start + d_az_total * ts + bend * np.sin(ts * math.pi)
        el_pts = el_start + (el_end - el_start) * (ts ** 1.12)

        az_min = float(az_pts.min()) - 2.0
        az_max = float(az_pts.max()) + 2.0
        el_min = max(4.0, float(el_pts.min()) - 1.5)
        el_max = min(88.0, float(el_pts.max()) + 1.5)

        y_lo = max(0, int(math.floor((90.0 - el_max) / 108.0 * h)))
        y_hi = min(h, int(math.ceil((90.0 - el_min) / 108.0 * h)))
        x_lo_raw = int(math.floor(az_min / 360.0 * w))
        x_hi_raw = int(math.ceil(az_max / 360.0 * w))
        if y_hi <= y_lo or x_hi_raw <= x_lo_raw:
            continue

        yy = np.arange(y_lo, y_hi, dtype=np.int32)
        xx_raw = np.arange(x_lo_raw, x_hi_raw + 1, dtype=np.int32)
        xx = xx_raw % w

        el_grid = elev_deg_2d[yy, 0][:, None]
        az_grid = (xx_raw.astype(np.float32) / w * 360.0)[None, :]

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
            cos_m = max(math.cos(math.radians(0.5 * (ay0 + ay1))), 0.25)
            dist = np.sqrt(((az_grid - px_c) * cos_m) ** 2 + (el_grid - py_c) ** 2)
            t_loc = (s_i + u_p) / n_seg
            sig = 0.055 + 0.16 * (1.0 - t_loc)
            taper = (np.maximum(np.sin(t_loc * math.pi), 0.0) ** 0.55) * (0.30 + 0.70 * t_loc)
            val = np.exp(-0.5 * (dist / sig) ** 2) * taper
            best_val = np.maximum(best_val, val)

        trail_col = np.array([0.92, 0.94, 0.96], dtype=np.float32)
        img[np.ix_(yy, xx)] += trail_col[None, None, :] * (best_val * opacity_c)[:, :, None]

        az_tip = float(az_pts[-1])
        el_tip = float(el_pts[-1])
        cos_t = max(math.cos(math.radians(el_tip)), 0.25)
        dist_tip = np.sqrt(((az_grid - az_tip) * cos_t) ** 2 + (el_grid - el_tip) ** 2)
        glint = np.exp(-0.5 * (dist_tip / 0.09) ** 2) * 0.45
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

    # Distant Telosian coastal bluffs & scarred ash-slate highlands + restored pine ridges (2D-lit, zero stripes!)
    p1d = phi[0]
    far_cliffs = 1.4 + fbm_1d_periodic(p1d, 7, 241, octaves=5) * 4.5
    img = composite_horizon_range(
        img, elev, phi, far_cliffs,
        base_col=(0.24, 0.34, 0.38), haze_col=(0.48, 0.60, 0.63),
        haze_mix=0.56, sun_dir=sun, sun_lit_col=(0.56, 0.64, 0.60),
        edge_soft_deg=0.14, ridge_detail_seed=245,
    )
    near_bluffs = 0.2 + fbm_1d_periodic(p1d + 1.4, 12, 247, octaves=5) * 2.5
    img = composite_horizon_range(
        img, elev, phi, near_bluffs,
        base_col=(0.16, 0.24, 0.22), haze_col=(0.35, 0.45, 0.48),
        haze_mix=0.35, sun_dir=sun, sun_lit_col=(0.36, 0.44, 0.34),
        edge_soft_deg=0.11, ridge_detail_seed=251,
    )

    img = apply_subhorizon_fog_skirt(img, elev, fog, start_deg=-1.5, full_deg=-11.0)
    return finalize_and_save(img, "pr_sky_telos.png")


# ---------------------------------------------------------------------------
# 3. TELOS POLAR PLATEAU — 4K Glacial Sun, Parhelia & Alpine Peaks (`pr_sky_telos_polar.png`)
# ---------------------------------------------------------------------------

def build_telos_polar() -> Path:
    dx, dy, dz, elev, phi = make_direction_grid(-18.0, 90.0, W_HI, H_HI)
    # Matches `261tel` sun_direction (crisp low polar sun ~32 deg)
    sun = _norm((0.58, 0.62, 0.528))
    fog = (0.34, 0.42, 0.52)

    img = sky_gradient(
        elev,
        [
            (-18.0, fog),
            (-2.0, (0.52, 0.62, 0.74)),
            (4.0, (0.72, 0.80, 0.88)),
            (14.0, (0.48, 0.63, 0.79)),
            (32.0, (0.24, 0.40, 0.62)),
            (62.0, (0.12, 0.22, 0.42)),
            (90.0, (0.08, 0.14, 0.31)),
        ],
    )

    img = add_sun_and_scattering(
        img, dx, dy, dz, sun,
        halo_col=(0.86, 0.92, 1.00),
        disc_col=(0.98, 0.99, 1.00),
        halo_strength=0.30,
        mie_strength=0.26,
        disc_deg=1.25,
        disc_strength=0.86,
        horizon_warm_boost=0.08,
    )

    # Authentic Arctic ice-crystal optics: whisper-soft 22-degree ice halo + realistic horizontal
    # parhelia ("sun dogs") flanking the sun at +/-22 deg azimuth (no harsh green compass ring!)
    elev_deg = np.degrees(elev)
    cos_t = np.clip(dx * sun[0] + dy * sun[1] + dz * sun[2], -1.0, 1.0)
    ang_deg = np.degrees(np.arccos(cos_t))
    sun_el_deg = math.degrees(math.asin(float(sun[2])))
    sun_az_deg = math.degrees(math.atan2(float(sun[1]), float(sun[0]))) % 360.0
    phi_deg = np.degrees(phi)
    d_az_sun = ((phi_deg - sun_az_deg + 180.0) % 360.0) - 180.0
    above_hor = _smoothstep(2.0, 12.0, elev_deg)
    # Soft spectral atmospheric ice ring (subtle inner warm edge -> outer cool white shimmer)
    ring_22 = np.exp(-((ang_deg - 22.0) / 1.75) ** 2) * above_hor * 0.065
    parhelia = (
        np.exp(-((np.abs(d_az_sun) - 22.5) / 2.4) ** 2)
        * np.exp(-((elev_deg - sun_el_deg) / 2.2) ** 2)
        * above_hor
        * 0.16
    )
    img += np.array([0.90, 0.94, 1.00], dtype=np.float32) * ring_22[:, :, None]
    img += np.array([0.98, 0.93, 0.86], dtype=np.float32) * parhelia[:, :, None]

    # Delicate high-altitude glacial aurora silk curtain in the deep northern zenith
    aur_n = ridged_3d(dx * 2.4 + 0.5, dy * 2.4 - 1.1, dz * 0.6, 261, octaves=4)
    aur_band = _smoothstep(26.0, 50.0, elev_deg) * _smoothstep(80.0, 54.0, elev_deg)
    aur_mask = np.clip((aur_n - 0.63) * 3.0, 0.0, 1.0) * aur_band * 0.14
    img += np.array([0.36, 0.80, 0.82], dtype=np.float32) * aur_mask[:, :, None]

    # Crisp distant orbital arc of Citadel Station high over the polar horizon
    img = render_orbital_ring(
        img, dx, dy, dz, sun,
        normal_vec=(0.18, -0.78, 0.60),
        center_shift=(0.0, 0.0, -0.45),
        ring_col=(0.76, 0.84, 0.92),
        highlight_col=(0.96, 0.98, 1.00),
        band_half_width=0.0065,
        opacity=0.36,
        min_elev_deg=4.0,
    )

    # Wind-scoured arctic cirrus & blowing polar cloud decks
    img = render_cloud_layer(
        img, dx, dy, dz, sun,
        seed=263, altitude=1.45, scale=1.65, coverage=0.50, sharpness=2.9,
        opacity=0.54, lit_col=(0.90, 0.94, 0.98), shadow_col=(0.44, 0.54, 0.68),
        rim_col=(0.98, 0.99, 1.00), warp_amt=0.58, stretch=(1.8, 0.7),
        min_elev_deg=2.5, fade_elev_deg=14.0, octaves=5,
    )

    # Jagged, serrated, 2D-lit glacial alpine peak ranges around 360 deg (ZERO vertical stripes!)
    p1d = phi[0]
    far_ridge_a = 1.0 - np.abs(fbm_1d_periodic(p1d, 8, 269, octaves=6, gain=0.54) * 2.0 - 1.0)
    far_ridge_b = 1.0 - np.abs(fbm_1d_periodic(p1d + 0.7, 19, 273, octaves=4, gain=0.50) * 2.0 - 1.0)
    peaks_far = 2.0 + (far_ridge_a ** 1.35) * 6.8 + (far_ridge_b ** 1.6) * 1.9
    img = composite_horizon_range(
        img, elev, phi, peaks_far,
        base_col=(0.34, 0.44, 0.58), haze_col=(0.56, 0.67, 0.79),
        haze_mix=0.46, sun_dir=sun, sun_lit_col=(0.86, 0.91, 0.98),
        edge_soft_deg=0.10, ridge_detail_seed=275, alpine_snow=True,
    )

    near_ridge_a = 1.0 - np.abs(fbm_1d_periodic(p1d + 1.8, 12, 271, octaves=6, gain=0.54) * 2.0 - 1.0)
    near_ridge_b = 1.0 - np.abs(fbm_1d_periodic(p1d + 2.9, 28, 279, octaves=4, gain=0.48) * 2.0 - 1.0)
    peaks_near = 0.5 + (near_ridge_a ** 1.30) * 3.8 + (near_ridge_b ** 1.5) * 1.2
    img = composite_horizon_range(
        img, elev, phi, peaks_near,
        base_col=(0.24, 0.34, 0.48), haze_col=(0.44, 0.54, 0.67),
        haze_mix=0.28, sun_dir=sun, sun_lit_col=(0.84, 0.90, 0.97),
        edge_soft_deg=0.08, ridge_detail_seed=277, alpine_snow=True,
    )

    img = apply_subhorizon_fog_skirt(img, elev, fog, start_deg=-1.5, full_deg=-11.0)
    return finalize_and_save(img, "pr_sky_telos_polar.png")


# ---------------------------------------------------------------------------
# 4. TELOS CITADEL STATION ORBIT — 4K Pinpoint Deep Space + Telos IV Limb (`pr_sky_telos_citadel.png`)
# ---------------------------------------------------------------------------

def build_telos_citadel() -> Path:
    dx, dy, dz, elev, phi = make_direction_grid(-90.0, 90.0, W_HI, H_HI)
    h, w = elev.shape
    elev_deg = np.degrees(elev)

    # Crisp high orbital sun (ENE, az ~38 deg, elev ~+34 deg) motivating sunlit rims on Telos IV,
    # the crescent Telosian moon, and Citadel Station's far orbital ring consistently!
    sun = _norm((0.653, 0.510, 0.559))

    # 1. DEEP VELVET-OBSIDIAN STAR WARS SPACE + SUBTLE GALACTIC RIM DUST BAND
    # Kept rich & dark (zero washed-out grey-blue wallpaper!), with delicate cosmic nebula depth.
    g_n = _norm((0.58, -0.36, 0.73))
    gal_lat = np.abs(dx * g_n[0] + dy * g_n[1] + dz * g_n[2])
    gal_band = np.exp(-((gal_lat) / 0.25) ** 2)
    gal_core = np.exp(-((gal_lat) / 0.10) ** 2)

    neb_lo = fbm_3d(dx * 2.4 + 1.3, dy * 2.4 - 0.8, dz * 2.4 + 0.4, 201, octaves=5)
    neb_hi = fbm_3d(dx * 6.5 - 2.1, dy * 6.5 + 1.4, dz * 6.5 - 1.1, 203, octaves=4)
    dust_rift = ridged_3d(dx * 4.4 + 0.7, dy * 4.4 - 1.9, dz * 4.4, 204, octaves=4)

    img = np.zeros((h, w, 3), dtype=np.float32)
    img += np.array([0.004, 0.007, 0.014], dtype=np.float32)
    # Subtle cool cerulean-indigo galactic dust cloud carved by dark interstellar dust lanes
    neb_dens = np.clip((neb_lo * 0.72 + neb_hi * 0.28) - 0.34, 0.0, 1.0) ** 1.45
    rift_cut = 1.0 - np.clip((dust_rift - 0.54) * 2.4, 0.0, 0.72) * gal_core
    img += np.array([0.028, 0.048, 0.082], dtype=np.float32) * (neb_dens * (0.28 + 0.72 * gal_band) * rift_cut)[:, :, None]
    # Delicate warm-silver starlight glow strictly in the narrow core of the Galactic Rim band
    img += np.array([0.022, 0.027, 0.038], dtype=np.float32) * (np.clip(neb_hi - 0.43, 0.0, 1.0) * gal_core * rift_cut)[:, :, None]

    # 2. RAZOR-SHARP 4K IMAX PINPOINT STARFIELD (ZERO GIANT BLURRY COTTON BALLS!)
    img = render_pinpoint_starfield(
        img, dx, dy, dz,
        seed=205,
        density_scale=1.22,
        brightness=1.10,
        galactic_normal=(0.58, -0.36, 0.73),
    )

    # Crisp distant Telos-system star with tight photographic corona + subtle diffraction star-cross
    img = add_sun_and_scattering(
        img, dx, dy, dz, sun,
        halo_col=(0.50, 0.70, 0.95),
        disc_col=(0.98, 0.97, 0.93),
        halo_strength=0.055,
        mie_strength=0.072,
        disc_deg=0.46,
        disc_strength=0.80,
        horizon_warm_boost=0.0,
    )
    # Whisper-fine optical 4-point diffraction flare around the distant orbital sun
    s_up = np.array([0.0, 0.0, 1.0], dtype=np.float32)
    s_r = np.cross(s_up, sun); s_r /= np.linalg.norm(s_r) + 1e-8
    s_u = np.cross(sun, s_r); s_u /= np.linalg.norm(s_u) + 1e-8
    s_dot = dx * sun[0] + dy * sun[1] + dz * sun[2]
    s_x = dx * s_r[0] + dy * s_r[1] + dz * s_r[2]
    s_y = dx * s_u[0] + dy * s_u[1] + dz * s_u[2]
    spike_h = np.exp(-((s_y / 0.0022) ** 2)) * np.exp(-((s_x / 0.055) ** 2))
    spike_v = np.exp(-((s_x / 0.0022) ** 2)) * np.exp(-((s_y / 0.042) ** 2))
    spikes = (s_dot > 0.85).astype(np.float32) * (spike_h + spike_v) * 0.24
    img += np.array([0.82, 0.90, 0.98], dtype=np.float32) * spikes[:, :, None]

    # 3. CRISP RAY-TRACED TELOSIAN CRESCENT MOON IN SOUTHERN SKY (`202tel`, `203tel`, `209tel`, `204tel`!)
    # Positioned cleanly ABOVE the orbital ring (zero tangent overlap!) at az=282 deg, elev=+22.0 deg
    def telos_moon_surf(lx, ly, lz, ndotl, cos_view):
        reg = fbm_3d(lx * 4.2 + 0.9, ly * 4.2 - 1.4, lz * 4.2 + 0.5, 291, octaves=5)
        crat = ridged_3d(lx * 7.5 - 1.8, ly * 7.5 + 2.1, lz * 7.5, 293, octaves=4)
        maria = fbm_3d(lx * 2.0 + 2.4, ly * 2.0 - 0.7, lz * 2.0, 295, octaves=4)
        mare_m = _smoothstep(0.42, 0.62, maria)[:, None]
        highland = np.array([0.66, 0.68, 0.72], dtype=np.float32)
        dark_mare = np.array([0.30, 0.34, 0.40], dtype=np.float32)
        albedo = highland * (1.0 - mare_m) + dark_mare * mare_m
        albedo *= (0.76 + 0.34 * reg + 0.16 * crat)[:, None]
        # Subtle cool cerulean Telos-shine on the night hemisphere
        night = _smoothstep(0.15, -0.25, ndotl)[:, None]
        emissive = albedo * night * np.array([0.032, 0.052, 0.080], dtype=np.float32)
        return albedo, emissive

    img = render_celestial_sphere(
        img, dx, dy, dz,
        center_az_deg=282.0, center_elev_deg=22.0, angular_radius_deg=3.1,
        sun_dir=sun, surface_fn=telos_moon_surf,
        atmo_rim_col=(0.56, 0.74, 0.92), atmo_rim_strength=0.14,
        sky_veil=0.0, ambient_dark_boost=0.008,
    )

    # 4. GRAND DISTANT CITADEL STATION OUTER ORBITAL RING ARC (SWEEPING ACROSS SOUTHERN DEEP SPACE!)
    # Tilted cleanly (`n = (+0.09, 0.21, 0.973)`) so it sweeps gracefully at +12..+13 deg right above
    # South Citadel towers (`203tel`, `202tel`, `204tel` Ithorian, `209tel`), stays cleanly below the
    # crescent moon (+22 deg), AND dips to +5 deg at az=315 deg (`222tel` Ravager) so ZERO tangent
    # intersects the Ravager's hull! Drawn BEFORE Telos IV so Telos IV naturally occludes its back arc.
    n_ring = _norm((0.09, 0.21, 0.973))
    signed_r = dx * n_ring[0] + dy * n_ring[1] + dz * n_ring[2]
    dist_r = np.abs(signed_r)
    u_r = _norm((n_ring[1], -n_ring[0], 0.0))
    v_r = np.cross(n_ring, u_r)
    ang_r = np.arctan2(dx * v_r[0] + dy * v_r[1] + dz * v_r[2], dx * u_r[0] + dy * u_r[1] + dz * u_r[2])

    bw = 0.0050
    # Crisp twin outer brushed-alloy orbital spine rails + fine lattice truss + spaced modular ring hubs
    rail_hi = np.exp(-((signed_r - bw * 0.56) / (bw * 0.14)) ** 2)
    rail_lo = np.exp(-((signed_r + bw * 0.56) / (bw * 0.14)) ** 2)
    core_truss = np.exp(-((dist_r) / (bw * 0.48)) ** 2) * (0.28 + 0.42 * (np.clip(np.cos(ang_r * 160.0), 0.0, 1.0) ** 8.0))
    ring_hubs = (np.clip(np.cos(ang_r * 24.0 + 0.4), 0.0, 1.0) ** 28.0) * np.exp(-((dist_r) / (bw * 1.15)) ** 2) * 0.85
    sub_pylons = (np.clip(np.cos(ang_r * 24.0 + 0.4), 0.0, 1.0) ** 54.0) * _smoothstep(-bw * 2.2, -bw * 0.8, signed_r) * _smoothstep(bw * 0.1, -bw * 0.4, signed_r) * 0.55

    ring_sun = 0.38 + 0.62 * np.clip(dx * sun[0] + dy * sun[1] + dz * sun[2] + 0.35, 0.0, 1.0)
    ring_top = _smoothstep(-bw * 0.6, bw * 0.6, signed_r)
    ring_col = (
        np.array([0.18, 0.24, 0.33], dtype=np.float32) * (1.0 - (ring_top * 0.55 + ring_sun * 0.35)[:, :, None])
        + np.array([0.66, 0.74, 0.84], dtype=np.float32) * (ring_top * 0.55 + ring_sun * 0.35)[:, :, None]
    )
    ring_alpha = np.clip((rail_hi + rail_lo) * 0.75 + core_truss + ring_hubs + sub_pylons, 0.0, 0.90) * 0.78
    img = img * (1.0 - ring_alpha[:, :, None]) + ring_col * ring_alpha[:, :, None]

    # Delicate pinpoint amber & cyan station beacons spaced cleanly along the orbital ring hubs
    beacons_amber = (np.clip(np.cos(ang_r * 48.0 + 0.4), 0.0, 1.0) ** 90.0) * np.exp(-((dist_r) / (bw * 0.22)) ** 2)
    beacons_cyan = (np.clip(np.cos(ang_r * 48.0 + 0.4 + math.pi), 0.0, 1.0) ** 110.0) * np.exp(-((dist_r) / (bw * 0.20)) ** 2)
    img += np.array([0.92, 0.72, 0.40], dtype=np.float32) * (beacons_amber * 0.55)[:, :, None]
    img += np.array([0.42, 0.78, 0.96], dtype=np.float32) * (beacons_cyan * 0.45)[:, :, None]

    # 5. SHOWSTOPPER 3951 BBY LANDMARK: COLOSSAL RAY-TRACED CURVED TELOS IV IN LOW ORBIT!!
    # Centered at az=106 deg, elev=-40.0 deg, angular_radius=54.5 deg so its unmistakable curved
    # glowing Rayleigh horizon arcs RIGHT THROUGH every North viewport (`+14.5 deg` at az=106,
    # `+12.4 deg` dead-North at az=90, curving smoothly down to `+6.4 deg` at az=75 -> `0 deg` at
    # az=65!) with ink-black pinpoint-star deep space clearly visible ABOVE the planetary curve in
    # `201tel` Hangar Bay, `204tel` North Apartments, AND `208tel` Bumani Exchange!
    def telos_iv_surf(lx, ly, lz, ndotl, cos_view):
        # High-frequency NASA Blue-Marble orbital geology: sharp fractal coastlines, scarred
        # Darth Malak bombardment basins, turquoise shallows, emerald Ithorian restoration zones,
        # and razor-crisp multi-scale cyclonic weather bands!
        cont_lo = fbm_3d(lx * 5.2 + 0.8, ly * 5.2 - 0.5, lz * 5.2 + 1.1, 213, octaves=5)
        cont_mid = fbm_3d(lx * 16.0 - 1.7, ly * 16.0 + 2.3, lz * 16.0 - 0.8, 215, octaves=4)
        cont_hi = fbm_3d(lx * 42.0 + 0.4, ly * 42.0 - 1.1, lz * 42.0 + 2.6, 216, octaves=3)
        cont = cont_lo * 0.58 + cont_mid * 0.28 + cont_hi * 0.14

        scars = ridged_3d(lx * 11.0 - 1.4, ly * 11.0 + 1.1, lz * 11.0 + 0.5, 217, octaves=5)
        scars_fine = ridged_3d(lx * 34.0 + 0.8, ly * 34.0 - 2.6, lz * 34.0, 218, octaves=3)
        rest_patch = fbm_3d(lx * 8.5 - 0.5, ly * 8.5 + 2.1, lz * 8.5 - 0.3, 223, octaves=5)

        # Crisp swirling orbital cyclone spiral arms & sharp broken cumulus cloud fronts!
        wx = fbm_3d(lx * 7.2 + 2.1, ly * 7.2 - 1.2, lz * 7.2, 227, octaves=3) - 0.5
        wy = fbm_3d(lx * 7.2 - 1.6, ly * 7.2 + 2.5, lz * 7.2, 229, octaves=3) - 0.5
        wz = fbm_3d(lx * 7.2 + 0.4, ly * 7.2 + 0.9, lz * 7.2 - 2.0, 230, octaves=3) - 0.5
        qx = lx + wx * 0.26
        qy = ly + wy * 0.26
        qz = lz + wz * 0.26
        cl_lo = fbm_3d(qx * 10.5, qy * 6.8, qz * 10.5, 233, octaves=5)
        cl_mid = ridged_3d(qx * 24.0 + 1.2, qy * 15.5 - 0.7, qz * 24.0, 235, octaves=4)
        cl_hi = fbm_3d(qx * 54.0 - 2.1, qy * 38.0 + 1.8, qz * 54.0, 236, octaves=3)
        clouds = cl_lo * 0.52 + cl_mid * 0.26 + cl_hi * 0.22

        # Deep sapphire-cerulean Telosian oceans -> vivid turquoise continental shelf reefs
        ocean_deep = np.array([0.028, 0.125, 0.270], dtype=np.float32)
        ocean_mid = np.array([0.058, 0.255, 0.410], dtype=np.float32)
        ocean_shal = np.array([0.125, 0.475, 0.560], dtype=np.float32)
        mid_m = _smoothstep(0.32, 0.44, cont)[:, None]
        shal_m = _smoothstep(0.435, 0.492, cont)[:, None]
        ocean_col = ocean_deep * (1.0 - mid_m) + ocean_mid * mid_m
        ocean_col = ocean_col * (1.0 - shal_m) + ocean_shal * shal_m

        # Specular orbital sun glint across ocean basins
        glint = (np.maximum(ndotl, 0.0) ** 3.2) * (np.maximum(cos_view, 0.0) ** 1.3) * (1.0 - _smoothstep(0.47, 0.515, cont))
        ocean_col = ocean_col + np.array([0.24, 0.39, 0.48], dtype=np.float32) * (glint * 0.52)[:, None]

        # Scarred ash-ochre bombardment craters vs healing emerald-olive Ithorian restoration zones
        scar_ash = np.array([0.24, 0.21, 0.19], dtype=np.float32)
        scar_ochre = np.array([0.56, 0.39, 0.23], dtype=np.float32)
        rest_emerald = np.array([0.14, 0.48, 0.29], dtype=np.float32)
        rest_meadow = np.array([0.40, 0.54, 0.26], dtype=np.float32)

        land_m = _smoothstep(0.488, 0.506, cont)[:, None]
        scar_m = _smoothstep(0.46, 0.72, scars * 0.58 + scars_fine * 0.42)[:, None]
        rest_m = _smoothstep(0.44, 0.63, rest_patch)[:, None] * (1.0 - scar_m * 0.50)

        land_scar = scar_ash * (1.0 - scar_m) + scar_ochre * scar_m
        heal_t = _smoothstep(0.52, 0.70, rest_patch)[:, None]
        land_heal = rest_emerald * (1.0 - heal_t) + rest_meadow * heal_t
        land_col = land_scar * (1.0 - rest_m) + land_heal * rest_m
        land_col *= (0.72 + 0.52 * scars_fine)[:, None]

        # Polar ice shelf gleam toward high planetary latitude
        ice_m = _smoothstep(0.56, 0.76, ly + (cont - 0.5) * 0.24)[:, None]
        base = ocean_col * (1.0 - land_m) + land_col * land_m
        base = base * (1.0 - ice_m * 0.85) + np.array([0.82, 0.90, 0.96], dtype=np.float32) * (ice_m * 0.85)

        # Crisp cloud shadow offset on ocean/land beneath cloud tops
        cl_sh = fbm_3d((qx + 0.011) * 10.5, (qy - 0.009) * 6.8, qz * 10.5, 233, octaves=4)
        c_shad = np.clip((cl_sh - 0.495) * 3.4, 0.0, 0.62)[:, None]
        base *= (1.0 - c_shad * 0.54)

        # Crisp high-contrast sunlit swirling cyclone clouds (sharp edges, never cotton blur!)
        c_alpha = np.clip((clouds - 0.515) * 5.2, 0.0, 0.94)[:, None]
        c_alpha = c_alpha * c_alpha * (3.0 - 2.0 * c_alpha)
        c_col = np.array([0.92, 0.95, 0.98], dtype=np.float32)
        base = base * (1.0 - c_alpha) + c_col * c_alpha

        # Atmospheric sapphire scatter thickening cleanly near the curved limb
        limb_veil = ((1.0 - cos_view) ** 2.4 * 0.56)[:, None]
        base = base * (1.0 - limb_veil) + np.array([0.22, 0.60, 0.96], dtype=np.float32) * limb_veil

        # Glowing warm-amber & emerald Ithorian restoration biodome clusters on twilight/night side
        night_side = _smoothstep(0.18, -0.16, ndotl)
        city_n = fbm_3d(lx * 44.0 + 3.1, ly * 44.0 - 1.7, lz * 44.0, 239, octaves=3)
        dome_pts = np.clip((city_n - 0.64) * 10.0, 0.0, 1.0) * _smoothstep(0.49, 0.54, cont) * (1.0 - c_alpha[:, 0] * 0.55)
        emissive = (
            np.array([0.95, 0.72, 0.36], dtype=np.float32) * (dome_pts * night_side * 0.76)[:, None]
            + np.array([0.24, 0.80, 0.64], dtype=np.float32) * (dome_pts * _smoothstep(0.52, 0.70, rest_patch) * night_side * 0.56)[:, None]
        )
        return base, emissive

    img = render_celestial_sphere(
        img, dx, dy, dz,
        center_az_deg=106.0, center_elev_deg=-40.0, angular_radius_deg=54.5,
        sun_dir=sun, surface_fn=telos_iv_surf,
        atmo_rim_col=(0.24, 0.64, 1.00), atmo_rim_strength=0.78,
        sky_veil=0.0, ambient_dark_boost=0.010,
    )

    # Razor-crisp luminous Rayleigh atmospheric horizon arc hugging Telos IV's sunlit curved limb!
    az_p = math.radians(106.0)
    el_p = math.radians(-40.0)
    P_tel = np.array([math.cos(el_p) * math.cos(az_p), math.cos(el_p) * math.sin(az_p), math.sin(el_p)], dtype=np.float32)
    dot_tel = np.clip(dx * P_tel[0] + dy * P_tel[1] + dz * P_tel[2], -1.0, 1.0)
    ang_tel = np.degrees(np.arccos(dot_tel))
    d_limb = ang_tel - 54.5  # > 0 is just outside Telos IV's curved horizon in black space
    limb_vx = dx - P_tel[0] * dot_tel
    limb_vy = dy - P_tel[1] * dot_tel
    limb_vz = dz - P_tel[2] * dot_tel
    l_norm = np.sqrt(limb_vx * limb_vx + limb_vy * limb_vy + limb_vz * limb_vz) + 1e-8
    limb_sun = (limb_vx * sun[0] + limb_vy * sun[1] + limb_vz * sun[2]) / l_norm
    sun_arc = _smoothstep(-0.30, 0.48, limb_sun + float(P_tel @ sun) * 0.28)
    atmo_tight = np.exp(-((d_limb - 0.12) / 0.42) ** 2) * _smoothstep(-0.45, 0.10, d_limb) * 0.64
    atmo_wide = np.exp(-((d_limb - 0.68) / 1.45) ** 2) * _smoothstep(-0.35, 0.35, d_limb) * 0.22
    img += np.array([0.22, 0.62, 1.00], dtype=np.float32) * ((atmo_tight + atmo_wide) * (0.30 + 0.70 * sun_arc))[:, :, None]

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
    import argparse

    global TEX_DIR

    ap = argparse.ArgumentParser(description="Generate clean-room 3951 BBY panoramic sky domes.")
    ap.add_argument(
        "--pack-dir",
        type=Path,
        default=None,
        help="Optional pack/ root directory (default: <repo>/pack)",
    )
    ap.add_argument("presets", nargs="*", help="Optional subset of sky presets to build")
    ns = ap.parse_args()
    if ns.pack_dir is not None:
        TEX_DIR = ns.pack_dir.resolve() / "textures"

    TEX_DIR.mkdir(parents=True, exist_ok=True)
    only = {a.strip().lower() for a in ns.presets if a.strip()}
    selected = [(n, fn) for (n, fn) in BUILDERS if not only or n in only]
    t0 = time.perf_counter()
    print(f"Generating {len(selected)} clean-room 3951 BBY panoramic skies into {TEX_DIR}...")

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
