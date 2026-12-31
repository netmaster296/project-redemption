#!/usr/bin/env python3
"""
Project Redemption -- Bespoke 4K Radiant Coastal Telos IV Surface Sky Dome (`231tel` / `233tel`)
Clean-room procedural 3D spherical atmosphere generator -> `pack/textures/pr_tel_surf_sky.png`
plus a 6-panel 3D perspective viewport preview sheet for visual QA.

"The sun is gorgeous. It's a beautiful day on Telos... a beautiful day to DIE."

Coordinate convention (exact 1:1 match with `engine/render/src/env_overhaul.rs::build_sky_dome_geometry`):
  - 4096 x 2048 equirectangular planetary dome (`elev` from +90 deg at v=0 down to -18 deg at v=1;
    horizon 0 deg sits at v = 90/108 = 0.8333).
  - Azimuth phi = u * 2*pi (+X at u=0, +Y at u=0.25, -X at u=0.5, -Y at u=0.75).
  - Sun disc & golden Mie scattering are locked 1:1 to `planetary_lighting.rs::TELOS_231_SUN_DIRECTION`
    (`sun_direction = [0.5535, 0.7085, 0.4384]`, azimuth 52 deg ENE over the coastal ocean bay,
    elevation 26.0 deg) so the blazing sun shines directly over 231tel's sparkling turquoise ocean
    & Restoration Shield perimeter while raking across the blasted western basalt cliffs!
  - Uses chromaticity-preserving max-channel tone compression strictly <= 208/255 (below `glow.rs`'s
    216/255 G/B bloom threshold) so the golden corona and crepuscular sunbeams stay vivid and
    incandescent instead of desaturating into grey!

Strictly writes ONLY `pr_tel_surf_sky.png` (and optional preview PNG) -- NEVER touches `201tel..209tel`
Citadel Station skies or `pr_sky_telos_citadel.png`.

Usage:
  python tools/assets/build_telos_surface_sky.py --pack-dir C:\\Users\\Jack\\project-redemption\\pack `
      --preview-out C:\\Users\\Jack\\.gemini\\antigravity-cli\\brain\\e3c87a06-31c8-470a-ac44-b01b3b864e4a\\telos_surface_sky_preview_v2.png
"""

from __future__ import annotations

import argparse
import math
import time
from pathlib import Path

import numpy as np
from PIL import Image, ImageDraw

W = 4096
H = 2048
MIN_ELEV_DEG = -18.0
MAX_ELEV_DEG = 90.0

# Synchronized 1:1 with `planetary_lighting.rs::TELOS_231_SUN_DIRECTION` & `TELOS_231_FOG_COLOUR`
# Azimuth 52 deg (NNE-E, shining directly over 231tel's coastal ocean bay & offshore shield arc!),
# Elevation 26.0 deg (directly visible in 3rd-person gameplay vistas, long crisp cliff shadows!)
DEFAULT_SUN_DIR = (0.5535, 0.7085, 0.4384)
DEFAULT_FOG_RGB = (0.38, 0.54, 0.64)


# ---------------------------------------------------------------------------
# Vectorized 3D Spherical Noise & Math (Zero Seams, Zero Polar Pinching)
# ---------------------------------------------------------------------------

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


def fbm_3d(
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
        val += value_noise_3d(x * freq, y * freq, z * freq, seed + o * 97) * amp
        norm += amp
        freq *= lacunarity
        amp *= gain
    return val / norm


def fbm_1d_periodic(phi: np.ndarray, base_freq: int, seed: int, octaves: int = 5, gain: float = 0.52) -> np.ndarray:
    val = np.zeros_like(phi, dtype=np.float32)
    amp = 0.5
    norm = 0.0
    freq = base_freq
    for o in range(octaves):
        t = (phi / (2.0 * math.pi)) * freq
        i0 = np.floor(t).astype(np.int32)
        f = t - i0
        u = f * f * (3.0 - 2.0 * f)
        i0_m = np.mod(i0, freq)
        i1_m = np.mod(i0 + 1, freq)
        z0 = np.zeros_like(i0_m)
        v0 = _hash3(i0_m, z0, z0, seed + o * 71)
        v1 = _hash3(i1_m, z0, z0, seed + o * 71)
        val += (v0 + (v1 - v0) * u) * amp
        norm += amp
        freq *= 2
        amp *= gain
    return val / norm


def make_grid(w: int = W, h: int = H):
    u = (np.arange(w, dtype=np.float32) + 0.5) / w
    v = (np.arange(h, dtype=np.float32) + 0.5) / h
    phi = u * (2.0 * math.pi)
    elev = np.radians(MAX_ELEV_DEG * (1.0 - v) + MIN_ELEV_DEG * v)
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


def sky_gradient(elev_deg: np.ndarray, stops: list[tuple[float, tuple[float, float, float]]]) -> np.ndarray:
    h, w = elev_deg.shape
    out = np.zeros((h, w, 3), dtype=np.float32)
    stops = sorted(stops, key=lambda s: s[0])
    out[:, :, :] = np.array(stops[0][1], dtype=np.float32)
    for (e0, c0), (e1, c1) in zip(stops[:-1], stops[1:]):
        t = _smoothstep(e0, e1, elev_deg)
        c1_a = np.array(c1, dtype=np.float32)
        out = out * (1.0 - t[:, :, None]) + c1_a * t[:, :, None]
    return out


# ---------------------------------------------------------------------------
# Bespoke Radiant Telos Surface Coastal Sky Synthesizer (Chromaticity-Preserving!)
# ---------------------------------------------------------------------------

def build_telos_surface_sky(
    sun_dir_xyz: tuple[float, float, float] = DEFAULT_SUN_DIR,
    fog_rgb: tuple[float, float, float] = DEFAULT_FOG_RGB,
) -> np.ndarray:
    dx, dy, dz, elev, phi = make_grid(W, H)
    elev_deg = np.degrees(elev)
    sun = _norm(sun_dir_xyz)
    cos_t = np.clip(dx * sun[0] + dy * sun[1] + dz * sun[2], -1.0, 1.0)
    pos_c = np.maximum(cos_t, 0.0)
    ang_deg = np.degrees(np.arccos(cos_t))
    above_hor = _smoothstep(-2.5, 2.5, elev_deg)

    # -----------------------------------------------------------------------
    # 1. BREATHTAKING COASTAL CERULEAN-SAPPHIRE ATMOSPHERE
    #    Rich, crisp blue sky right up to the solar corona so the golden sun
    #    blazes with stunning warm-vs-cool contrast (ZERO chalky grey haze!).
    # -----------------------------------------------------------------------
    img = sky_gradient(
        elev_deg,
        [
            (-18.0, fog_rgb),
            (-2.0,  (0.42, 0.59, 0.68)),
            (1.5,   (0.56, 0.72, 0.78)),
            (7.5,   (0.36, 0.61, 0.79)),
            (18.0,  (0.17, 0.44, 0.73)),
            (36.0,  (0.085, 0.29, 0.60)),
            (62.0,  (0.045, 0.175, 0.46)),
            (90.0,  (0.028, 0.120, 0.35)),
        ],
    )

    # Azimuthal solar warmth strictly near the low coastal horizon + deep sapphire anti-solar sky
    sun_az_2d = np.clip(
        (dx * sun[0] + dy * sun[1]) / np.maximum(np.hypot(dx, dy) * math.hypot(float(sun[0]), float(sun[1])), 1e-4),
        -1.0,
        1.0,
    )
    anti_sun = np.clip(-sun_az_2d, 0.0, 1.0) * _smoothstep(5.0, 35.0, elev_deg) * _smoothstep(78.0, 38.0, elev_deg)
    img *= (1.0 - anti_sun[:, :, None] * np.array([0.24, 0.10, 0.02], dtype=np.float32))

    # Warm sunlit apricot-gold coastal horizon blush toward the sun (strictly low elev 0..15 deg!)
    hor_gold = np.exp(-((elev_deg - 2.8) / 9.5) ** 2) * (np.maximum(sun_az_2d, 0.0) ** 2.4) * above_hor
    img = img * (1.0 - hor_gold[:, :, None] * 0.24) + np.array([0.82, 0.66, 0.42], dtype=np.float32) * (hor_gold * 0.34)[:, :, None]

    # -----------------------------------------------------------------------
    # 2. ICONIC ORBITAL CITADEL STATION ARC HIGH ACROSS THE NW-TO-N SKY
    #    Tilted cleanly ABOVE and CLEAR of the ENE sun (zero solar-disc tangent!)
    #    sweeping across NW -> N -> W high above the ocean & shield arc!
    # -----------------------------------------------------------------------
    n_r = _norm((0.52, -0.34, 0.783))
    s_r = np.array([0.0, 0.0, -0.22], dtype=np.float32)
    rx = dx - s_r[0]
    ry = dy - s_r[1]
    rz = dz - s_r[2]
    r_len = np.sqrt(rx * rx + ry * ry + rz * rz) + 1e-8
    rx /= r_len
    ry /= r_len
    rz /= r_len
    signed_d = rx * n_r[0] + ry * n_r[1] + rz * n_r[2]
    dist_r = np.abs(signed_d)
    u_ax = _norm((n_r[1], -n_r[0], 0.0))
    v_ax = np.cross(n_r, u_ax)
    ring_ang = np.arctan2(rx * v_ax[0] + ry * v_ax[1] + rz * v_ax[2], rx * u_ax[0] + ry * u_ax[1] + rz * u_ax[2])
    above_ring = _smoothstep(8.0, 22.0, elev_deg)

    bw = 0.0110
    rail1 = np.exp(-((signed_d - bw * 0.56) / (bw * 0.13)) ** 2)
    rail2 = np.exp(-((signed_d + bw * 0.56) / (bw * 0.13)) ** 2)
    truss = np.exp(-(dist_r / (bw * 0.62)) ** 2) * (0.26 + 0.46 * (np.clip(np.cos(ring_ang * 108.0), 0.0, 1.0) ** 8.0))
    hub_w = np.clip(np.cos(ring_ang * 14.0 + 0.3), 0.0, 1.0)
    major_hub = (hub_w ** 18.0) * _smoothstep(0.023, 0.009, dist_r)
    ventral_pylon = (hub_w ** 44.0) * _smoothstep(-0.036, -0.019, signed_d) * _smoothstep(0.002, -0.007, signed_d)
    biodome = (np.clip(np.cos(ring_ang * 14.0 + 0.3 + math.pi), 0.0, 1.0) ** 30.0) * np.exp(-((signed_d - 0.009) / 0.006) ** 2)

    top_rim = _smoothstep(-0.010, 0.010, signed_d)
    sun_glint_r = pos_c ** 2.2
    hull_sh = np.array([0.28, 0.45, 0.68], dtype=np.float32)
    hull_hi = np.array([0.96, 0.90, 0.78], dtype=np.float32)
    r_lit = np.clip(top_rim * 0.58 + sun_glint_r * 0.40, 0.0, 1.0)[:, :, None]
    ring_col = hull_sh * (1.0 - r_lit) + hull_hi * r_lit
    # Softly attenuate ring right inside blazing sun disc so sun outshines orbital ring naturally
    ring_sun_clear = _smoothstep(4.0, 14.0, ang_deg)
    ring_alpha = np.clip(((rail1 + rail2) * 0.64 + truss * 0.50 + major_hub * 0.74 + ventral_pylon * 0.54) * above_ring * ring_sun_clear * 0.52, 0.0, 0.58)
    img = img * (1.0 - ring_alpha[:, :, None]) + ring_col * ring_alpha[:, :, None]
    dome_a = np.clip(biodome * above_ring * ring_sun_clear * 0.44, 0.0, 0.50)
    img = img * (1.0 - dome_a[:, :, None]) + np.array([0.48, 0.80, 0.78], dtype=np.float32) * dome_a[:, :, None]

    # -----------------------------------------------------------------------
    # 3. CRISP SCULPTED SUNLIT COASTAL CLOUDS (DRAWN BEFORE FINAL SOLAR FLARE
    #    SO GOLDEN SUNBEAMS & SUN CORONA GLOW RADIANTLY OVER CLOUD EDGES!)
    # -----------------------------------------------------------------------
    sun_rift = _smoothstep(5.5, 18.0, ang_deg)

    def add_coastal_clouds(
        canvas: np.ndarray,
        *,
        seed: int,
        altitude: float,
        scale: float,
        coverage: float,
        sharpness: float,
        opacity: float,
        lit_col: tuple[float, float, float],
        shadow_col: tuple[float, float, float],
        rim_col: tuple[float, float, float],
        warp: float,
        stretch: tuple[float, float],
        min_el: float,
        fade_el: float,
        octaves: int,
        respect_sun_rift: float = 0.80,
    ) -> np.ndarray:
        R_e = 18.0
        dz_cl = np.maximum(dz, 0.015)
        t_sh = np.minimum(np.sqrt((R_e * dz_cl) ** 2 + 2.0 * R_e * altitude + altitude * altitude) - R_e * dz_cl, 9.5)
        px = dx * t_sh * scale * stretch[0]
        py = dy * t_sh * scale * stretch[1]
        pz = (dz * t_sh + 1.0) * scale * 0.55

        if warp > 0.0:
            wx = fbm_3d(px * 0.68 + 3.7, py * 0.68 - 2.1, pz * 0.68, seed + 19, octaves=3) - 0.5
            wy = fbm_3d(px * 0.68 - 4.3, py * 0.68 + 5.3, pz * 0.68, seed + 43, octaves=3) - 0.5
            px_w, py_w = px + wx * warp, py + wy * warp
        else:
            px_w, py_w = px, py

        base = fbm_3d(px_w, py_w, pz, seed, octaves=octaves)
        step = 0.22 * scale
        base_sun = fbm_3d(px_w + sun[0] * step, py_w + sun[1] * step, pz + sun[2] * step * 0.4, seed, octaves=max(3, octaves - 1))

        dens = np.clip((base - (1.0 - coverage)) * sharpness, 0.0, 1.0)
        dens = dens * dens * (3.0 - 2.0 * dens)
        rift_mul = (1.0 - respect_sun_rift) + respect_sun_rift * sun_rift
        # Clear high zenith cleanly (`elev > 62..82 deg`) so looking straight up along the 340m shield rays
        # reveals serene, deep sapphire-cerulean zenith sky with ZERO zenith pole smudge/pinch!
        zenith_clear = _smoothstep(82.0, 58.0, elev_deg)
        alpha = np.clip(dens * opacity * _smoothstep(min_el, fade_el, elev_deg) * rift_mul * zenith_clear, 0.0, 0.88)

        sun_diff = np.clip(0.50 + (base - base_sun) * 4.6 + pos_c * 0.28, 0.0, 1.0)
        # Warm golden backlit silver lining on cloud edges framing the sun (strictly <= 180/255 so sun core dominates!)
        silver_lining = np.clip((1.0 - dens) * 2.2 * (pos_c ** 5.0), 0.0, 1.0)

        lc = np.array(lit_col, dtype=np.float32)
        sc = np.array(shadow_col, dtype=np.float32)
        rc = np.array(rim_col, dtype=np.float32)
        c_rgb = np.clip(
            sc * (1.0 - sun_diff[:, :, None]) + lc * sun_diff[:, :, None] + rc * (silver_lining * 0.50)[:, :, None],
            0.0,
            0.70,
        )
        return canvas * (1.0 - alpha[:, :, None]) + c_rgb * alpha[:, :, None]

    # High feathery sunlit ice-cirrus ribbons (highlights capped <= 0.70 -> <= 178/255)
    img = add_coastal_clouds(
        img,
        seed=2311, altitude=2.35, scale=1.55, coverage=0.44, sharpness=2.5, opacity=0.38,
        lit_col=(0.69, 0.67, 0.62), shadow_col=(0.32, 0.48, 0.66), rim_col=(0.74, 0.63, 0.38),
        warp=0.62, stretch=(1.75, 0.72), min_el=6.5, fade_el=20.0, octaves=4, respect_sun_rift=0.70,
    )
    # Sculpted billowing Mediterranean coastal cumulus with crisp golden-ivory tops & cool sapphire undersides!
    img = add_coastal_clouds(
        img,
        seed=2319, altitude=1.04, scale=1.45, coverage=0.46, sharpness=4.2, opacity=0.80,
        lit_col=(0.70, 0.67, 0.59), shadow_col=(0.24, 0.40, 0.59), rim_col=(0.74, 0.60, 0.34),
        warp=0.42, stretch=(1.22, 0.92), min_el=2.5, fade_el=13.0, octaves=5, respect_sun_rift=0.92,
    )

    # -----------------------------------------------------------------------
    # 4. THE GORGEOUS RADIANT GOLDEN TELOS SUN!!
    #    Tight rich honey-gold Mie aureole -> incandescent gold-cream corona ->
    #    razor-crisp blazing solar core + delicate golden crepuscular rays!
    #    (NO huge chalky 30-deg white fog! Deep vibrant blue stays crisp right
    #    around the golden corona so the sun pops like real Mediterranean sunshine!)
    # -----------------------------------------------------------------------
    s_up_ref = np.array([0.0, 0.0, 1.0], dtype=np.float32)
    s_right = np.cross(s_up_ref, sun)
    s_right /= np.linalg.norm(s_right) + 1e-8
    s_up = np.cross(sun, s_right)
    s_up /= np.linalg.norm(s_up) + 1e-8
    sx_l = dx * s_right[0] + dy * s_right[1] + dz * s_right[2]
    sy_l = dx * s_up[0] + dy * s_up[1] + dz * s_up[2]
    s_ang = np.arctan2(sy_l, sx_l)

    # 4a. Rich warm honey-gold atmospheric aureole (tight, luminous, saturated gold -- NOT grey-white!)
    aureole_wide = np.exp(-((ang_deg / 14.0) ** 1.65)) * 0.42
    aureole_tight = np.exp(-((ang_deg / 5.4) ** 1.85)) * 0.82
    # 4b. Crisp warm golden crepuscular rays radiating delicately around the sun
    ray_pat = (
        0.46 * (0.5 + 0.5 * np.cos(s_ang * 10.0 + 0.3)) ** 4
        + 0.34 * (0.5 + 0.5 * np.cos(s_ang * 16.0 - 0.8)) ** 5
        + 0.20 * (0.5 + 0.5 * np.cos(s_ang * 6.0 + 1.1)) ** 3
    )
    sun_rays = (
        ray_pat
        * np.exp(-((ang_deg / 16.5) ** 1.7))
        * _smoothstep(1.3, 4.0, ang_deg)
        * (cos_t > 0.72).astype(np.float32)
        * 0.38
    )
    # 4c. Subtle photographic 6-point optical star-glint on the blazing disc
    glint_6 = (
        (np.abs(np.cos(s_ang * 3.0 + 0.15)) ** 28.0)
        * np.exp(-((ang_deg / 8.0) ** 1.6))
        * (cos_t > 0.90).astype(np.float32)
        * 0.38
    )
    # 4d. Razor-crisp incandescent solar disc core (angular radius 1.85 deg!)
    disc_r = 1.85
    disc_rim = np.exp(-((ang_deg / 2.65) ** 2.4)) * 0.75
    disc_core = _smoothstep(disc_r * 1.32, disc_r * 0.72, ang_deg)

    # Blend warm rich golden-amber corona smoothly over the blue sky (slightly dimming blue channel
    # inside the tight golden corona so gold + blue never cancel into neutral grey!)
    gold_t = np.clip((aureole_wide * 0.56 + aureole_tight * 0.86 + sun_rays * 0.68) * above_hor, 0.0, 0.95)
    gold_col = np.array([0.815, 0.630, 0.235], dtype=np.float32)
    img = img * (1.0 - gold_t[:, :, None] * 0.70) + gold_col * (gold_t * 0.88)[:, :, None]

    # Reserve exact incandescent inner corona + crisp hot-white-gold solar disc to be applied AFTER
    # shoulder compression so the blazing sun ALWAYS reaches [208, 205, 192] while clouds stay <= 180!
    champ_t = np.clip((disc_rim + glint_6 * 0.78) * above_hor, 0.0, 1.0)
    core_t = np.clip(disc_core * above_hor, 0.0, 1.0)

    # -----------------------------------------------------------------------
    # 5. INFINITE-HORIZON RESTORATION SHIELD WALLS & VIOLENT CHAOS WASTE DIVIDE!
    #    Inside / Overhead & Northern Coastal Bay (az 28..136 deg): radiant golden
    #    sun, pure deep sapphire sky, sparkling ocean -- an Ithorian paradise!
    #    Beyond the Shield Perimeter (West, South, East & Far NW/NE flanks):
    #    desolate dead red-dust & scorched-obsidian Chaos Waste, swirling rust-red
    #    dust storms, sickly yellow-green acid haze, and distant receding shield
    #    curtains marching to infinity along the horizon -- sharply DIVIDED from
    #    the calm sunlit Restoration Zone!
    # -----------------------------------------------------------------------
    phi_deg = np.degrees(phi)
    p1d = phi[0]

    # Open sunlit turquoise ocean bay window centered on NNE/N (`az ~ 28..140 deg`),
    # keeping the ENTIRE coastal ocean below the golden ENE sun 100% pure sparkling turquoise sea!
    # Strictly restrict the dead Chaos Waste badlands, red dust storm & acid haze to exterior land
    # sectors (`az ~ 146..360` and `0..24` -- West, South-West, South, South-East, East)!
    ocean_daz = np.abs(((np.degrees(p1d) - 84.0 + 180.0) % 360.0) - 180.0)
    ocean_arc = _smoothstep(64.0, 48.0, ocean_daz)
    waste_mask_1d = np.clip(1.0 - ocean_arc, 0.0, 1.0)
    waste_mask = waste_mask_1d[None, :]

    # 5a. Violent turbulent rust-red dust storm bank churning outside the shields (`elev 0..17 deg`)
    #     Visibly sheared off into a sharp atmospheric divide wall by the Restoration Shields!
    R_w = 14.0
    dz_w = np.maximum(dz, 0.012)
    t_w = np.minimum(np.sqrt((R_w * dz_w) ** 2 + 2.0 * R_w * 0.65 + 0.42) - R_w * dz_w, 8.0)
    wx_p = dx * t_w * 1.45
    wy_p = dy * t_w * 1.45
    wz_p = (dz * t_w + 0.5) * 1.85
    # Shear turbulence sideways so the exterior red dust storm looks genuinely violent & roiling!
    w_warp = fbm_3d(wx_p * 0.75 + 2.1, wy_p * 0.75 - 3.4, wz_p * 0.85, 23881, octaves=3) - 0.5
    dust_turb = fbm_3d(wx_p + w_warp * 0.95, wy_p - w_warp * 0.85, wz_p * 1.15, 23893, octaves=5)
    dust_billow = np.clip((dust_turb - 0.30) * 2.6, 0.0, 1.0)
    dust_billow = dust_billow * dust_billow * (3.0 - 2.0 * dust_billow)
    # Sharp upper cap at ~15..19 deg (held down & separated from the serene sapphire Restoration dome!)
    storm_ceiling = 15.8 + 4.8 * fbm_1d_periodic(p1d + 0.7, 9, 23899, octaves=4)[None, :]
    dust_elev_env = _smoothstep(-1.5, 2.0, elev_deg) * _smoothstep(storm_ceiling + 3.5, storm_ceiling - 5.8, elev_deg)
    # Keep solar disc rift clean so the gorgeous coastal sun blazes unclouded!
    dust_alpha = np.clip(dust_billow * dust_elev_env * waste_mask * _smoothstep(10.0, 26.0, ang_deg) * 0.82, 0.0, 0.82)
    # Dark turbulent rust-crimson / burnt-ochre storm shadows lit along upper edges by warm dust scatter
    dust_dark = np.array([0.22, 0.075, 0.050], dtype=np.float32)
    dust_mid = np.array([0.52, 0.19, 0.100], dtype=np.float32)
    dust_crest = np.array([0.64, 0.29, 0.135], dtype=np.float32)
    crest_t = _smoothstep(3.0, 14.0, elev_deg) * np.clip(dust_turb * 1.2, 0.0, 1.0)
    dust_rgb = (
        dust_dark * (1.0 - dust_billow[:, :, None])
        + dust_mid * dust_billow[:, :, None]
        + (dust_crest - dust_mid) * (crest_t * 0.55)[:, :, None]
    )
    img = img * (1.0 - dust_alpha[:, :, None]) + dust_rgb * dust_alpha[:, :, None]

    # 5b. Sickly yellow-amber sulfuric acid-mist haze pooling along lower wasteland craters (`elev 0..7.5 deg`)
    acid_n = fbm_3d(wx_p * 1.3 + 5.2, wy_p * 1.3 - 1.8, wz_p * 1.1, 23917, octaves=4)
    acid_band = (
        np.clip((acid_n - 0.42) * 3.0, 0.0, 1.0)
        * _smoothstep(-1.0, 1.4, elev_deg)
        * _smoothstep(8.4, 1.8, elev_deg)
        * waste_mask
        * 0.48
    )
    img = img * (1.0 - acid_band[:, :, None] * 0.58) + np.array([0.48, 0.50, 0.10], dtype=np.float32) * (acid_band * 0.72)[:, :, None]

    # 5c. Crisp luminous Cyan-Emerald Atmospheric Shield Divide Glow + Infinite Perspective Shield Columns
    #     Stretching away to the horizon along SW (248..268), NW (142..162), NE (12..28), SE (296..314)
    #     so the continent-spanning shield walls visually march on to infinity!
    shield_divide_glow = (
        np.exp(-(((elev_deg - 15.2) / 4.2) ** 2))
        * waste_mask
        * _smoothstep(10.0, 24.0, ang_deg)
        * 0.18
    )
    img += np.array([0.14, 0.56, 0.62], dtype=np.float32) * shield_divide_glow[:, :, None]

    horizon_shield_runs = [
        # (az_deg, width_deg, height_deg, strength) -- perspective-receding infinite shield rays to horizon!
        (144.0, 1.30, 18.5, 0.28),
        (151.5, 0.95, 14.8, 0.22),
        (157.5, 0.72, 11.8, 0.17),
        (162.0, 0.55, 9.2,  0.13),
        (250.0, 1.25, 18.0, 0.26),
        (257.5, 0.92, 14.2, 0.20),
        (263.0, 0.68, 10.8, 0.15),
        (267.5, 0.50, 8.4,  0.11),
        (296.0, 1.20, 17.0, 0.25),
        (303.5, 0.88, 13.4, 0.19),
        (309.5, 0.64, 10.2, 0.14),
        (24.0,  1.25, 17.5, 0.25),
        (17.5,  0.90, 13.6, 0.19),
        (12.0,  0.65, 10.4, 0.14),
        (7.5,   0.48, 8.2,  0.11),
    ]
    for sh_az, sh_w, sh_h, sh_str in horizon_shield_runs:
        daz_s = ((phi_deg - sh_az + 180.0) % 360.0) - 180.0
        beam = (
            np.exp(-((daz_s / sh_w) ** 2))
            * _smoothstep(0.0, 2.2, elev_deg)
            * _smoothstep(sh_h, 2.2, elev_deg)
        )
        img += np.array([0.16, 0.64, 0.72], dtype=np.float32) * (beam * sh_str)[:, :, None]

    # -----------------------------------------------------------------------
    # 6. DEAD BARREN CHAOS WASTE HORIZON RIDGES (ZERO VEGETATION!) + CRYSTAL NORTH SEA
    #    Jagged scorched-obsidian craters & rust-red dead mesas strictly across W/S/E;
    #    pure sparkling sunlit turquoise coastal ocean across the open northern bay (`az 28..140`)!
    # -----------------------------------------------------------------------
    crag_a = fbm_1d_periodic(p1d, 11, 2341, octaves=5)
    crag_b = fbm_1d_periodic(p1d + 1.4, 17, 2347, octaves=5)
    # Sharpen jagged volcanic ridges so the Chaos Waste skyline reads as cleaved mesas, not flat hills!
    far_ridge = (5.2 * waste_mask_1d) * (0.20 + 0.80 * (crag_a ** 1.35))
    near_bluff = (3.1 * waste_mask_1d) * (0.18 + 0.82 * (crag_b ** 1.45))

    def _comp_ridge(canvas: np.ndarray, h_1d: np.ndarray, base_c, haze_c, lit_c, h_mix: float, soft_deg: float) -> np.ndarray:
        h_2d = h_1d[None, :]
        # Taper ridges smoothly at the coastal shoreline (-2.6..0.2 deg) so barren headlands meet
        # the horizon cleanly instead of projecting a dark vertical wall below sea level!
        mask = (
            _smoothstep(h_2d + soft_deg, h_2d - soft_deg, elev_deg)
            * _smoothstep(0.15, 0.70, h_2d)
            * _smoothstep(-2.6, 0.25, elev_deg)
        )
        rel_h = np.clip((h_2d - elev_deg) / np.maximum(h_2d + 5.0, 1.0), 0.0, 1.0)
        step_px = max(1, W // 768)
        dh = (np.roll(h_1d, -step_px) - np.roll(h_1d, step_px)) / (2.0 * step_px * 360.0 / W)
        tx = -np.sin(p1d)
        ty = np.cos(p1d)
        sun_az = tx * float(sun[0]) + ty * float(sun[1])
        sun_face = np.clip(dh * sun_az * 2.0 + 0.36, 0.0, 1.0)
        crest = _smoothstep(0.45, 0.0, rel_h)
        bc = np.array(base_c, dtype=np.float32)
        hc = np.array(haze_c, dtype=np.float32)
        lc = np.array(lit_c, dtype=np.float32)
        col = bc[None, None, :] * (1.0 - (sun_face[None, :] * crest * 0.50)[:, :, None]) + lc[None, None, :] * (sun_face[None, :] * crest * 0.50)[:, :, None]
        lh = np.clip(h_mix + (1.0 - h_mix) * _smoothstep(0.2, -2.4, elev_deg) * 0.85, 0.0, 1.0)
        col = col * (1.0 - lh[:, :, None]) + hc[None, None, :] * lh[:, :, None]
        return canvas * (1.0 - mask[:, :, None]) + col * mask[:, :, None]

    # Far scorched red-dust mesas & dead obsidian craters (ZERO green vegetation!)
    img = _comp_ridge(img, far_ridge, (0.14, 0.075, 0.065), (0.44, 0.21, 0.13), (0.52, 0.24, 0.14), 0.50, 0.14)
    img = _comp_ridge(img, near_bluff, (0.09, 0.055, 0.055), (0.32, 0.16, 0.11), (0.36, 0.17, 0.11), 0.34, 0.10)

    # Pure crystal turquoise coastal sea + golden solar water shimmer across the ENTIRE northern ocean arc!
    sea_t = _smoothstep(0.2, -2.8, elev_deg) * _smoothstep(-12.5, -2.8, elev_deg) * ocean_arc[None, :]
    sea_glint = (np.maximum(sun_az_2d, 0.0) ** 16.0) * _smoothstep(0.2, -2.2, elev_deg) * _smoothstep(-10.0, -2.2, elev_deg) * ocean_arc[None, :]
    sea_base = np.array([0.24, 0.52, 0.66], dtype=np.float32)
    img = img * (1.0 - sea_t[:, :, None] * 0.62) + sea_base * (sea_t * 0.62)[:, :, None]
    img += np.array([0.56, 0.45, 0.18], dtype=np.float32) * (sea_glint * 0.62)[:, :, None]

    # Seamless sub-horizon fog skirt: gentle wide azimuth transition from northern azure coastal mist
    # to dusty exterior wasteland haze so there is ZERO harsh vertical edge below sea level!
    fog_t = _smoothstep(-1.4, -10.5, elev_deg)
    waste_sub_w = (1.0 - _smoothstep(82.0, 40.0, ocean_daz))[None, :]
    fog_ocean = np.array(fog_rgb, dtype=np.float32)
    fog_waste = np.array([0.40, 0.25, 0.20], dtype=np.float32)
    sub_fog = fog_ocean[None, None, :] * (1.0 - waste_sub_w[:, :, None] * 0.58) + fog_waste[None, None, :] * (waste_sub_w[:, :, None] * 0.58)
    img = img * (1.0 - fog_t[:, :, None]) + sub_fog * fog_t[:, :, None]

    # -----------------------------------------------------------------------
    # 7. CHROMATICITY-PRESERVING MAX-CHANNEL SHOULDER + FINAL BLAZING SOLAR CORE
    #    Background sky & clouds compress cleanly <= 0.715 (~182/255), then
    #    the incandescent champagne inner corona & razor-crisp hot-white-gold
    #    solar disc punch right to [208, 205, 192] (strictly <= 208 bloom-safe!)
    #    so the sun unmistakably dominates value hierarchy over every cloud!
    # -----------------------------------------------------------------------
    img = np.maximum(img, 0.0)
    peak = np.max(img, axis=-1, keepdims=True)
    knee = 0.60
    max_peak = 0.715
    span = max_peak - knee
    over = np.maximum(peak - knee, 0.0)
    mapped_peak = np.where(peak > knee, knee + (span * over) / (over + span), peak)
    scale = np.where(peak > 1e-6, mapped_peak / np.maximum(peak, 1e-6), 1.0)
    img = img * scale

    # Composite incandescent champagne-gold inner corona & crisp 6-point star glint (up to ~208,188,118)
    champ_col = np.array([208.0 / 255.0, 188.0 / 255.0, 114.0 / 255.0], dtype=np.float32)
    img = img * (1.0 - champ_t[:, :, None] * 0.82) + champ_col * (champ_t * 0.96)[:, :, None]

    # Composite razor-crisp blazing incandescent solar core right to [208, 205, 192] (bloom-safe max=208!)
    core_col = np.array([208.0 / 255.0, 205.0 / 255.0, 192.0 / 255.0], dtype=np.float32)
    img = img * (1.0 - core_t[:, :, None]) + core_col * core_t[:, :, None]

    arr = np.clip(np.rint(img * 255.0), 0.0, 208.0).astype(np.uint8)
    return arr


# ---------------------------------------------------------------------------
# Perspective Viewport Preview Renderer (3D Camera Sampling of the Sky Dome)
# ---------------------------------------------------------------------------

def render_perspective_view(
    equi_u8: np.ndarray,
    yaw_deg: float,
    pitch_deg: float,
    fov_v_deg: float = 58.0,
    out_w: int = 640,
    out_h: int = 360,
) -> np.ndarray:
    h_eq, w_eq = equi_u8.shape[:2]
    aspect = out_w / out_h
    tan_h = math.tan(math.radians(fov_v_deg * 0.5))
    tan_w = tan_h * aspect

    yy, xx = np.mgrid[0:out_h, 0:out_w].astype(np.float32)
    ndc_x = ((xx + 0.5) / out_w) * 2.0 - 1.0
    ndc_y = 1.0 - ((yy + 0.5) / out_h) * 2.0

    yr = math.radians(yaw_deg)
    pr = math.radians(pitch_deg)
    fwd = np.array([math.cos(pr) * math.cos(yr), math.cos(pr) * math.sin(yr), math.sin(pr)], dtype=np.float32)
    right = np.array([math.sin(yr), -math.cos(yr), 0.0], dtype=np.float32)
    up = np.cross(right, fwd)
    up /= np.linalg.norm(up) + 1e-8

    dx = fwd[0] + right[0] * (ndc_x * tan_w) + up[0] * (ndc_y * tan_h)
    dy = fwd[1] + right[1] * (ndc_x * tan_w) + up[1] * (ndc_y * tan_h)
    dz = fwd[2] + right[2] * (ndc_x * tan_w) + up[2] * (ndc_y * tan_h)
    inv_l = 1.0 / np.sqrt(dx * dx + dy * dy + dz * dz + 1e-8)
    dx *= inv_l
    dy *= inv_l
    dz *= inv_l

    phi = np.mod(np.arctan2(dy, dx), 2.0 * math.pi)
    el_deg = np.degrees(np.arcsin(np.clip(dz, -1.0, 1.0)))
    u = phi / (2.0 * math.pi)
    v = np.clip((MAX_ELEV_DEG - el_deg) / (MAX_ELEV_DEG - MIN_ELEV_DEG), 0.0, 0.9999)

    px = np.clip((u * w_eq).astype(np.int32), 0, w_eq - 1)
    py = np.clip((v * h_eq).astype(np.int32), 0, h_eq - 1)
    return equi_u8[py, px]


def save_preview_sheet(equi_u8: np.ndarray, sun_dir: tuple[float, float, float], out_path: Path) -> None:
    sun = _norm(sun_dir)
    sun_az = math.degrees(math.atan2(float(sun[1]), float(sun[0]))) % 360.0
    sun_el = math.degrees(math.asin(float(sun[2])))

    views = [
        (f"COASTAL SUN HERO VISTA (AZ {sun_az:.0f} NE, PITCH +16)", sun_az, 16.0),
        (f"NORTH OCEAN + CITADEL RING (AZ 95 N, PITCH +28)", 95.0, 28.0),
        (f"ANTI-SOLAR WEST CLIFFS SKY (AZ {(sun_az + 180) % 360:.0f} SW, PITCH +14)", (sun_az + 180.0) % 360.0, 14.0),
        (f"NW SHIELD ARC + RING (AZ 135 NW, PITCH +18)", 135.0, 18.0),
    ]
    pw, ph = 640, 360
    pad = 12
    bar = 26
    sheet_w = pw * 2 + pad * 3
    equi_h = 340
    sheet_h = (ph + bar) * 2 + equi_h + bar + pad * 4

    canvas = Image.new("RGB", (sheet_w, sheet_h), (18, 22, 28))
    draw = ImageDraw.Draw(canvas)

    for idx, (label, yaw, pitch) in enumerate(views):
        row, col = divmod(idx, 2)
        x0 = pad + col * (pw + pad)
        y0 = pad + row * (ph + bar + pad)
        draw.text((x0 + 6, y0 + 5), label, fill=(220, 232, 245))
        vp = render_perspective_view(equi_u8, yaw, pitch, fov_v_deg=58.0, out_w=pw, out_h=ph)
        canvas.paste(Image.fromarray(vp, mode="RGB"), (x0, y0 + bar))

    ey0 = pad * 3 + (ph + bar) * 2
    draw.text((pad + 6, ey0 + 5), f"FULL 4K (4096x2048) 360-DEG PANORAMA | SUN AZ={sun_az:.1f} EL={sun_el:.1f} | MAX_RGB={int(equi_u8.max())}", fill=(220, 232, 245))
    strip = Image.fromarray(equi_u8, mode="RGB").resize((sheet_w - 2 * pad, equi_h), Image.Resampling.LANCZOS)
    canvas.paste(strip, (pad, ey0 + bar))

    out_path.parent.mkdir(parents=True, exist_ok=True)
    canvas.save(out_path, format="PNG", optimize=True)


def main() -> int:
    ap = argparse.ArgumentParser(description="Build 4K radiant coastal Telos Surface sky dome (pr_tel_surf_sky.png).")
    ap.add_argument("--pack-dir", type=Path, default=Path(r"C:\Users\Jack\project-redemption\pack"))
    ap.add_argument("--preview-out", type=Path, default=None)
    ap.add_argument("--sun-dir", type=float, nargs=3, default=list(DEFAULT_SUN_DIR))
    ns = ap.parse_args()

    t0 = time.perf_counter()
    arr = build_telos_surface_sky(tuple(ns.sun_dir), DEFAULT_FOG_RGB)
    max_rgb = int(arr.max())
    seam_diff = float(np.abs(arr[:, 0, :].astype(np.float32) - arr[:, -1, :].astype(np.float32)).mean())
    assert arr.shape == (H, W, 3), f"Unexpected shape {arr.shape}"
    assert max_rgb <= 208, f"Max RGB {max_rgb} exceeds bloom-safe ceiling 208!"
    assert seam_diff < 2.0, f"Horizontal wrap seam diff {seam_diff:.2f} >= 2.0!"

    out_path = ns.pack_dir / "textures" / "pr_tel_surf_sky.png"
    out_path.parent.mkdir(parents=True, exist_ok=True)
    Image.fromarray(arr, mode="RGB").save(out_path, format="PNG", optimize=True)
    kb = out_path.stat().st_size / 1024.0
    dt = time.perf_counter() - t0
    print(f"[OK] {out_path} ({W}x{H}, {kb:.1f} KB, max_rgb={max_rgb}, seam_diff={seam_diff:.3f}, {dt:.2f}s)")

    if ns.preview_out is not None:
        save_preview_sheet(arr, tuple(ns.sun_dir), ns.preview_out)
        print(f"[OK] Preview sheet -> {ns.preview_out}")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
