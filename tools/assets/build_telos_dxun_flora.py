#!/usr/bin/env python3
"""
Project Redemption — Clean-Room 3951 BBY Dxunian & Onderonian Telos Restoration Flora Overhaul
(`tools/assets/build_telos_dxun_flora.py`, Python + Blender 4.5, `odyssey_z_up = true`)

Upgrades Telos Citadel Station's atrium planter beds (`203tel`, `204tel`, `220tel`, `221tel`)
AND decorates the `204tel` Ithorian Compound (`204telf` Reception + `204tele` Fountain Court,
Chodo Habat's Sanctuary & Vivarium Bio-Lab) into a lush, lore-accurate **Dxunian / Onderonian
terraforming test site** curated by Chodo Habat and the Ithorians!

Outputs (100% clean-room procedural synthesis, bloom-safe matte organic PBR, zero alpha-blend bloat):
  1. 16 room-scoped 1024x1024 botanical texture overrides in `pack/textures/overrides/`:
     - `{203tell,204telc,220telf,221tela}__grass.png`   (4-quadrant Dxun sword-ferns, Onderon sedge,
       plume ferns & rare Onderon jungle bracts calibrated per-module to `Grass_Emissive`)
     - `{203tell,204telc,220telf,221tela}__dan_grss.png` (damp volcanic humus, velvety emerald moss
       cushions, fallen fern pinnae & broadleaf creeping groundcover)
     - `203tell__tel_flwr.png` + `{204telc,220telf,221tela}__dan_flwr.png` (crisp vector-SDF
       pinnate ferns, tropical foliage & Iziz violet/crimson/amber jungle orchids across 4 bands)
     - `203tell__tel_nelp.png` + `{204telc,220telf,221tela}__dan_nelp.png` (deep-jade Dxunian
       water-lily pads with delicate cream-amber lotus buds)
  2. 5 ultra-lean closed-manifold 3D PBR atrium planter-bed flora GLBs (`pack/models/pr_tel_dxun_*.glb`):
     - `pr_tel_dxun_bed1.glb`, `pr_tel_dxun_bed2.glb`, `pr_tel_dxun_bed3.glb`,
       `pr_tel_dxun_bed4.glb`, `pr_tel_dxun_bed_west.glb`
     - ~1,700–2,100 tris per bed (total `203tel` <= 8.5k tris across 4 beds; `204tel` <= 4k tris
       across 2 beds), 100% opaque closed-manifold fronds, zero walkway/bench/water/tree clipping.
  3. 4 ultra-lean closed-manifold 3D PBR `204tel` Ithorian Compound terraforming GLBs (`pack/models/pr_tel_ith_*.glb`):
     - `pr_tel_ith_reception_garden.glb` (`204telf`: living vertical hydroponic wall + side soil plots)
     - `pr_tel_ith_court_gardens.glb`    (`204tele`: 4 bay-window soil test beds, window-pier vine
       trellises, west/east terraforming test stations, north entrance beds & corner specimens)
     - `pr_tel_ith_chodo_sanctuary.glb`  (`204tele`: vertical botanical wall panels + curated terrarium)
     - `pr_tel_ith_vivarium_lab.glb`     (`204tele`: hydroponic grow-wall racks + soil-core trays + ferns)

Usage:
  python tools/assets/build_telos_dxun_flora.py --textures-only [--pack-dir PATH]
  blender --background -t 4 --python tools/assets/build_telos_dxun_flora.py -- --models-only [--pack-dir PATH]
"""
from __future__ import annotations

import argparse
import math
import random
import struct
import sys
import tempfile
import zlib
from pathlib import Path

import numpy as np

SCRIPT_DIR = Path(__file__).resolve().parent
REPO_ROOT = SCRIPT_DIR.parent.parent
if str(SCRIPT_DIR) not in sys.path:
    sys.path.insert(0, str(SCRIPT_DIR))


def resolve_pack_dir(cli_pack: str | None) -> Path:
    if cli_pack:
        return Path(cli_pack)
    local = REPO_ROOT / "pack"
    if local.is_dir():
        return local
    main_repo = Path(r"C:\Users\Jack\project-redemption\pack")
    if main_repo.is_dir():
        return main_repo
    return local


# ==============================================================================
# PART 1: PURE NUMPY PNG WRITER & SEAMLESS BOTANICAL TEXTURE SYNTHESIS (1024px)
# ==============================================================================

def _png_chunk(tag: bytes, data: bytes) -> bytes:
    crc = zlib.crc32(tag + data) & 0xFFFFFFFF
    return struct.pack(">I", len(data)) + tag + data + struct.pack(">I", crc)


def write_png_u8(path: Path, arr: np.ndarray) -> None:
    """Fast standalone PNG writer (uint8 HxWx3 or HxWx4, no PIL required)."""
    path.parent.mkdir(parents=True, exist_ok=True)
    u8 = np.ascontiguousarray(arr, dtype=np.uint8)
    h, w, c = u8.shape
    color_type = 6 if c == 4 else 2
    raw = np.concatenate(
        [np.zeros((h, 1), dtype=np.uint8), u8.reshape(h, w * c)],
        axis=1,
    ).tobytes()
    ihdr = struct.pack(">IIBBBBB", w, h, 8, color_type, 0, 0, 0)
    idat = zlib.compress(raw, level=6)
    with path.open("wb") as f:
        f.write(b"\x89PNG\r\n\x1a\n")
        f.write(_png_chunk(b"IHDR", ihdr))
        f.write(_png_chunk(b"IDAT", idat))
        f.write(_png_chunk(b"IEND", b""))


def periodic_noise(size: int, seed: int, min_freq: float = 2.0, max_freq: float = 64.0, beta: float = 1.6) -> np.ndarray:
    rng = np.random.default_rng(seed)
    fy = np.fft.fftfreq(size)[:, None] * size
    fx = np.fft.rfftfreq(size)[None, :] * size
    freq = np.sqrt(fx * fx + fy * fy)
    amp = np.where((freq >= min_freq) & (freq <= max_freq), 1.0 / np.maximum(freq, 1.0) ** beta, 0.0)
    amp *= np.exp(-0.5 * (np.maximum(0.0, freq - max_freq * 0.72) / max(1.0, max_freq * 0.28)) ** 2)
    phase = rng.uniform(0.0, math.tau, size=amp.shape)
    spec = amp * (np.cos(phase) + 1j * np.sin(phase))
    spec[0, 0] = 0.0
    field = np.fft.irfft2(spec, s=(size, size)).astype(np.float32)
    mn, mx = float(field.min()), float(field.max())
    if mx - mn < 1e-6:
        return np.full((size, size), 0.5, dtype=np.float32)
    return (field - mn) / (mx - mn)


def box_blur_periodic(arr: np.ndarray, radius: int) -> np.ndarray:
    if radius <= 0:
        return arr.copy()
    k = 2 * radius + 1
    p = np.pad(arr, ((0, 0), (radius, radius)), mode="wrap")
    cs = np.cumsum(np.pad(p, ((0, 0), (1, 0))), axis=1, dtype=np.float64)
    h = ((cs[:, k:] - cs[:, :-k]) / k).astype(np.float32)
    p2 = np.pad(h, ((radius, radius), (0, 0)), mode="wrap")
    cs2 = np.cumsum(np.pad(p2, ((1, 0), (0, 0))), axis=0, dtype=np.float64)
    return ((cs2[k:, :] - cs2[:-k, :]) / k).astype(np.float32)


def height_shade_organic(
    base_rgb: np.ndarray,
    height: np.ndarray,
    bump_strength: float = 16.0,
    ao_strength: float = 0.42,
    spec_strength: float = 0.06,
    max_rgb: float = 185.0,
) -> np.ndarray:
    gx = (np.roll(height, -1, axis=1) - np.roll(height, 1, axis=1)) * 0.5 * bump_strength
    gy = (np.roll(height, -1, axis=0) - np.roll(height, 1, axis=0)) * 0.5 * bump_strength
    inv_len = 1.0 / np.sqrt(gx * gx + gy * gy + 1.0)
    nx, ny, nz = -gx * inv_len, -gy * inv_len, inv_len
    lx, ly, lz = -0.32, -0.46, 0.827
    ndl = np.clip(nx * lx + ny * ly + nz * lz, 0.0, 1.0)
    hx, hy, hz = lx, ly, lz + 1.0
    hn = math.sqrt(hx * hx + hy * hy + hz * hz)
    spec = np.power(np.clip((nx * hx + ny * hy + nz * hz) / hn, 0.0, 1.0), 12.0)

    blur_s = box_blur_periodic(height, 3)
    blur_m = box_blur_periodic(height, 11)
    concavity = np.clip((blur_s - height) * 4.2 + (blur_m - height) * 2.4, 0.0, 1.0)
    ao = np.clip(1.0 - concavity * ao_strength, 0.28, 1.0)
    shade = (0.60 + 0.48 * ndl) * ao
    out = base_rgb * shade[:, :, None] + (spec[:, :, None] * spec_strength) * (base_rgb * 0.5 + 64.0)
    return np.clip(out, 0.0, max_rgb)


def dilate_cutout_rgb(rgb: np.ndarray, alpha: np.ndarray, passes: int = 10) -> np.ndarray:
    """Alpha-bleed RGB dilation into transparent pixels so mipmaps & bilinear filtering have zero dark halos."""
    cur = rgb.copy()
    valid = alpha > 16
    for _ in range(passes):
        if np.all(valid):
            break
        acc = np.zeros_like(cur)
        cnt = np.zeros(alpha.shape, dtype=np.float32)
        for dy in (-1, 0, 1):
            for dx in (-1, 0, 1):
                if dx == 0 and dy == 0:
                    continue
                nv = np.roll(np.roll(valid, dy, axis=0), dx, axis=1)
                nr = np.roll(np.roll(cur, dy, axis=0), dx, axis=1)
                m = nv & (~valid)
                acc += nr * m[:, :, None]
                cnt += m
        fill = cnt > 0
        if not np.any(fill):
            break
        cur[fill] = acc[fill] / cnt[fill, None]
        valid = valid | fill
    return cur


# ------------------------------------------------------------------------------
# Analytical Botanical Vector Rasterizers (Crisp Ferns, Sword Blades & Orchids)
# ------------------------------------------------------------------------------

def _paint_curved_blade(
    rgb: np.ndarray,
    alpha: np.ndarray,
    hbuf: np.ndarray,
    x0: float,
    y0: float,
    length: float,
    angle_rad: float,
    bend: float,
    base_w: float,
    col_base: tuple[float, float, float],
    col_tip: tuple[float, float, float],
    col_vein: tuple[float, float, float],
    z_layer: float,
    wrap_x: bool = False,
    y_min: int = 0,
    y_max: int | None = None,
    x_min: int = 0,
    x_max: int | None = None,
) -> None:
    """Draws a smooth, broad, arched tropical sword-blade with central midrib vein & natural camber."""
    H, W = alpha.shape
    if y_max is None:
        y_max = H
    if x_max is None:
        x_max = W

    # Evaluate spine points to find tight bounding box
    dx = math.sin(angle_rad) * length
    dy = -math.cos(angle_rad) * length
    px = -dy * bend
    py = dx * bend
    pts_x = [x0 + dx * (k / 8.0) + px * (k / 8.0) ** 2 for k in range(9)]
    pts_y = [y0 + dy * (k / 8.0) + py * (k / 8.0) ** 2 for k in range(9)]
    pad = base_w + 3.0
    by0 = max(y_min, int(math.floor(min(pts_y) - pad)))
    by1 = min(y_max, int(math.ceil(max(pts_y) + pad)))
    if by1 <= by0:
        return

    bx0_raw = int(math.floor(min(pts_x) - pad))
    bx1_raw = int(math.ceil(max(pts_x) + pad))
    if not wrap_x:
        bx0 = max(x_min, bx0_raw)
        bx1 = min(x_max, bx1_raw)
        if bx1 <= bx0:
            return
        xs_idx = np.arange(bx0, bx1, dtype=np.int32)
        xs_f = xs_idx.astype(np.float32)
    else:
        span = bx1_raw - bx0_raw
        if span <= 0:
            return
        xs_f = np.arange(bx0_raw, bx1_raw, dtype=np.float32)
        xs_idx = (xs_f.astype(np.int32) - x_min) % (x_max - x_min) + x_min

    ys_idx = np.arange(by0, by1, dtype=np.int32)
    yy, xx = np.meshgrid(ys_idx.astype(np.float32), xs_f, indexing="ij")

    # Project onto quadratic blade curve via 2-step closest-t approximation along 16 polyline segments
    n_seg = 14
    ts = np.linspace(0.0, 1.0, n_seg + 1, dtype=np.float32)
    cx = x0 + dx * ts + px * (ts * ts)
    cy = y0 + dy * ts + py * (ts * ts)

    best_d2 = np.full(xx.shape, 1e9, dtype=np.float32)
    best_t = np.zeros(xx.shape, dtype=np.float32)
    best_side = np.zeros(xx.shape, dtype=np.float32)

    for i in range(n_seg):
        ax, ay = cx[i], cy[i]
        sx, sy = cx[i + 1] - ax, cy[i + 1] - ay
        l2 = sx * sx + sy * sy + 1e-6
        u = np.clip(((xx - ax) * sx + (yy - ay) * sy) / l2, 0.0, 1.0)
        ex = xx - (ax + sx * u)
        ey = yy - (ay + sy * u)
        d2 = ex * ex + ey * ey
        better = d2 < best_d2
        best_d2 = np.where(better, d2, best_d2)
        best_t = np.where(better, ts[i] + u * (ts[i + 1] - ts[i]), best_t)
        cross = ex * sy - ey * sx
        best_side = np.where(better, np.sign(cross), best_side)

    dist = np.sqrt(best_d2)
    # Tapered botanical sword-blade profile: fuller at 20..50%, sharp lanceolate tip!
    profile = np.sin(np.clip(best_t, 0.0, 1.0) ** 0.72 * math.pi * 0.92 + 0.24)
    profile *= np.clip((1.0 - best_t) * 2.6, 0.0, 1.0) ** 0.65
    half_w = np.maximum(0.8, base_w * profile)
    inside = dist <= half_w
    if not np.any(inside):
        return

    # Soft AA alpha near edge (stays crisp above alpha_test=0.4!)
    cov = np.clip((half_w - dist) / 1.35, 0.0, 1.0)
    a_new = np.clip(cov * 255.0, 0.0, 255.0).astype(np.uint8)
    u_lat = np.clip(dist / np.maximum(half_w, 0.5), 0.0, 1.0)

    # Central midrib + camber shading (one side catches slightly warmer light than the other!)
    vein = np.exp(-((u_lat * 5.2) ** 2)) * (1.0 - best_t * 0.45)
    camber = 0.88 + 0.14 * best_side * (1.0 - u_lat * 0.5)
    grad = np.clip(best_t ** 0.85, 0.0, 1.0)
    sh_root = 0.62 + 0.44 * np.clip(best_t * 1.45, 0.0, 1.0)

    c0 = np.array(col_base, dtype=np.float32)
    c1 = np.array(col_tip, dtype=np.float32)
    cv = np.array(col_vein, dtype=np.float32)

    blade_rgb = (c0[None, None, :] * (1.0 - grad[:, :, None]) + c1[None, None, :] * grad[:, :, None]) * (camber * sh_root)[:, :, None]
    blade_rgb = blade_rgb * (1.0 - vein[:, :, None] * 0.40) + cv[None, None, :] * (vein[:, :, None] * 0.40)
    blade_h = z_layer + 0.12 * best_t + 0.04 * (1.0 - u_lat)

    # Write where inside and above or equal layer
    yy_i = ys_idx[:, None]
    xx_i = xs_idx[None, :]
    cur_a = alpha[yy_i, xx_i]
    cur_h = hbuf[yy_i, xx_i]
    write_m = inside & ((blade_h >= cur_h - 0.015) | (cur_a < 128))
    if not np.any(write_m):
        return
    blend = np.where(write_m, cov, 0.0)
    old_rgb = rgb[yy_i, xx_i]
    # Opaque over empty; crisp alpha blend on silhouette edge
    eff = np.where(cur_a < 16, np.where(write_m, 1.0, 0.0), blend)
    rgb[yy_i, xx_i] = old_rgb * (1.0 - eff[:, :, None]) + blade_rgb * eff[:, :, None]
    alpha[yy_i, xx_i] = np.maximum(cur_a, np.where(write_m, a_new, 0)).astype(np.uint8)
    hbuf[yy_i, xx_i] = np.where(write_m & (a_new > 96), blade_h, cur_h)


def _paint_pinnate_fern(
    rgb: np.ndarray,
    alpha: np.ndarray,
    hbuf: np.ndarray,
    x0: float,
    y0: float,
    length: float,
    angle_rad: float,
    bend: float,
    frond_w: float,
    n_pairs: int,
    col_base: tuple[float, float, float],
    col_tip: tuple[float, float, float],
    col_vein: tuple[float, float, float],
    z_layer: float,
    wrap_x: bool = False,
    y_min: int = 0,
    y_max: int | None = None,
    x_min: int = 0,
    x_max: int | None = None,
) -> None:
    """Renders an unmistakable serrated Dxunian pinnate jungle fern frond (central rachis + paired arched pinnae!)."""
    # 1. Central stem / rachis
    _paint_curved_blade(
        rgb, alpha, hbuf,
        x0, y0, length, angle_rad, bend, max(2.2, frond_w * 0.065),
        col_base, col_vein, col_vein, z_layer,
        wrap_x=wrap_x, y_min=y_min, y_max=y_max, x_min=x_min, x_max=x_max,
    )
    dx = math.sin(angle_rad) * length
    dy = -math.cos(angle_rad) * length
    px = -dy * bend
    py = dx * bend
    # 2. Paired pinnae leaflets along the spine from t=0.14 to t=0.95
    for i in range(n_pairs):
        t = 0.14 + (i / max(1, n_pairs - 1)) * 0.81
        sx = x0 + dx * t + px * (t * t)
        sy = y0 + dy * t + py * (t * t)
        # Spine tangent angle
        tx = dx + 2.0 * px * t
        ty = dy + 2.0 * py * t
        tang_ang = math.atan2(tx, -ty)
        # Natural fern envelope: widest around t=0.35, gracefully tapering toward tip
        env = math.sin((t ** 0.72) * math.pi) * (1.0 - 0.18 * t)
        pinna_len = max(5.0, frond_w * env)
        pinna_w = max(2.2, pinna_len * 0.25)
        # Interpolate base->tip chlorophyll color along the frond
        cb = tuple(col_base[c] * (1.0 - t * 0.65) + col_tip[c] * (t * 0.65) for c in range(3))
        ct = tuple(col_base[c] * (1.0 - min(1.0, t * 0.8 + 0.25)) + col_tip[c] * min(1.0, t * 0.8 + 0.25) for c in range(3))
        for side in (-1.0, 1.0):
            # Pinnae angle forward ~56 degrees off the rachis with subtle droop
            pang = tang_ang + side * (0.98 - 0.30 * t)
            _paint_curved_blade(
                rgb, alpha, hbuf,
                sx, sy, pinna_len, pang, bend=side * 0.16, base_w=pinna_w,
                col_base=cb, col_tip=ct, col_vein=col_vein, z_layer=z_layer + 0.015 + t * 0.04,
                wrap_x=wrap_x, y_min=y_min, y_max=y_max, x_min=x_min, x_max=x_max,
            )


def _paint_onderon_orchid(
    rgb: np.ndarray,
    alpha: np.ndarray,
    hbuf: np.ndarray,
    cx: float,
    cy: float,
    radius: float,
    rot_rad: float,
    col_outer: tuple[float, float, float],
    col_inner: tuple[float, float, float],
    col_throat: tuple[float, float, float],
    z_layer: float,
    n_petals: int = 5,
    wrap_x: bool = False,
    y_min: int = 0,
    y_max: int | None = None,
    x_min: int = 0,
    x_max: int | None = None,
) -> None:
    """Analytical crisp 5-petal Onderonian rainforest star-orchid blossom (zero blobby dots!)."""
    H, W = alpha.shape
    if y_max is None:
        y_max = H
    if x_max is None:
        x_max = W
    pad = int(math.ceil(radius + 2.0))
    by0 = max(y_min, int(math.floor(cy - pad)))
    by1 = min(y_max, int(math.ceil(cy + pad)))
    if by1 <= by0:
        return
    bx0_raw = int(math.floor(cx - pad))
    bx1_raw = int(math.ceil(cx + pad))
    if not wrap_x:
        bx0, bx1 = max(x_min, bx0_raw), min(x_max, bx1_raw)
        if bx1 <= bx0:
            return
        xs_idx = np.arange(bx0, bx1, dtype=np.int32)
        xs_f = xs_idx.astype(np.float32)
    else:
        xs_f = np.arange(bx0_raw, bx1_raw, dtype=np.float32)
        xs_idx = (xs_f.astype(np.int32) - x_min) % (x_max - x_min) + x_min

    ys_idx = np.arange(by0, by1, dtype=np.int32)
    yy, xx = np.meshgrid(ys_idx.astype(np.float32), xs_f, indexing="ij")
    dx = xx - cx
    dy = yy - cy
    r = np.sqrt(dx * dx + dy * dy)
    ang = np.arctan2(dy, dx) - rot_rad
    # Star-orchid pointed petal silhouette
    petal_wave = np.power(np.clip(0.5 + 0.5 * np.cos(ang * n_petals), 0.0, 1.0), 0.65)
    r_lim = radius * (0.28 + 0.72 * petal_wave)
    inside = r <= r_lim
    if not np.any(inside):
        return
    cov = np.clip((r_lim - r) / 1.2, 0.0, 1.0)
    a_new = np.clip(cov * 255.0, 0.0, 255.0).astype(np.uint8)
    rn = np.clip(r / max(radius, 1.0), 0.0, 1.0)
    throat = np.exp(-((rn / 0.28) ** 2))
    c_out = np.array(col_outer, dtype=np.float32)
    c_in = np.array(col_inner, dtype=np.float32)
    c_th = np.array(col_throat, dtype=np.float32)
    col = c_in[None, None, :] * (1.0 - rn[:, :, None]) + c_out[None, None, :] * rn[:, :, None]
    col = col * (1.0 - throat[:, :, None]) + c_th[None, None, :] * throat[:, :, None]

    yy_i = ys_idx[:, None]
    xx_i = xs_idx[None, :]
    cur_a = alpha[yy_i, xx_i]
    rgb[yy_i, xx_i] = rgb[yy_i, xx_i] * (1.0 - cov[:, :, None]) + col * cov[:, :, None]
    alpha[yy_i, xx_i] = np.maximum(cur_a, a_new).astype(np.uint8)
    hbuf[yy_i, xx_i] = np.where(inside, np.maximum(hbuf[yy_i, xx_i], z_layer), hbuf[yy_i, xx_i])


# ------------------------------------------------------------------------------
# 1A. Dynamic Swaying Dxun/Onderon Grass & Fern 2x2 Atlas (`{room}__grass.png`)
# ------------------------------------------------------------------------------

def _render_dxun_grass_atlas(
    seed: int,
    cool_jade_boost: tuple[float, float, float],
    max_rgb: float = 248.0,
) -> tuple[np.ndarray, np.ndarray]:
    """
    1024x1024 2x2 Dxunian/Onderonian dynamic swaying grass & fern atlas (`alpha_test = 0.4`).
    Remember `grass.rs` multiplies diffuse RGB by each area's dark green `Grass_Emissive`!
    Therefore texels are authored in luminous calibrated jade/emerald/ivory-amber values so the
    final multiplied color renders as lush, deep emerald & mossy jade Dxun rainforest foliage!

    Quadrants (upright PNG — `decode_override_png` flips vertically to GL bottom-up):
      - Top-Right    (UR, prob 45-61%): Dense Dxun pinnate sword-ferns + lush rainforest sedge base
      - Bottom-Right (LR, prob 32-45%): Broad Onderonian variegated sword-grass & jungle sedge tuft
      - Top-Left     (UL, prob  6- 8%): Tall arching Dxunian feather-fern plume spray
      - Bottom-Left  (LL, prob  1- 2%): Rare Onderonian broadleaf tuft + warm amber/crimson bract spire
    """
    S = 1024
    Q = 512
    rng = random.Random(seed)
    rgb = np.zeros((S, S, 3), dtype=np.float32)
    alpha = np.zeros((S, S), dtype=np.uint8)
    hbuf = np.zeros((S, S), dtype=np.float32)

    # Helper to apply per-module `Grass_Emissive` compensation cleanly
    def c_cal(r: float, g: float, b: float) -> tuple[float, float, float]:
        return (
            min(max_rgb, r * cool_jade_boost[0]),
            min(max_rgb, g * cool_jade_boost[1]),
            min(max_rgb, b * cool_jade_boost[2]),
        )

    # Shared rich Dxun/Onderon calibrated chlorophyll palette (velvety mossy-emerald & deep rainforest
    # olive-jade tones so multiplying by KOTOR's Grass_Emissive yields atmospheric, non-neon jungle!)
    deep_jade = c_cal(62, 108, 86)
    mid_emerald = c_cal(104, 162, 122)
    sun_jade = c_cal(152, 202, 144)
    olive_frond = c_cal(144, 174, 104)
    pale_vein = c_cal(188, 218, 172)
    amber_bract = c_cal(238, 184, 108)
    crimson_bract = c_cal(228, 122, 106)

    # ------------------------------------------------------------------
    # QUADRANT UR (x=512..1024, y=0..512) — 45-61% OF ALL GRASS!
    # Dense Dxunian Sword-Ferns + Lush Layered Tropical Sedge Understory
    # ------------------------------------------------------------------
    qx0, qx1, qy0, qy1 = Q, S, 0, Q
    # Layer 1: Dense dark-jade basal sedge fullness so roots never look sparse or woody
    for i in range(36):
        bx = qx0 + 36 + (i / 35.0) * (Q - 72) + rng.uniform(-10, 10)
        ln = rng.uniform(135, 270)
        ang = ((bx - (qx0 + Q * 0.5)) / (Q * 0.5)) * 0.58 + rng.uniform(-0.28, 0.28)
        _paint_curved_blade(
            rgb, alpha, hbuf, bx, qy1 - 2, ln, ang, bend=ang * 0.45 + rng.uniform(-0.18, 0.18),
            base_w=rng.uniform(11.0, 17.5),
            col_base=deep_jade, col_tip=mid_emerald, col_vein=sun_jade,
            z_layer=0.20 + rng.uniform(0.0, 0.08),
            y_min=qy0 + 8, y_max=qy1, x_min=qx0 + 6, x_max=qx1 - 6,
        )
    # Layer 2: 6 iconic arching serrated Dxun pinnate fern fronds fanning naturally across the tuft!
    fern_specs_ur = [
        (qx0 + 135, 310, -0.58, -0.28, 56, 15),
        (qx0 + 195, 385, -0.26, -0.20, 62, 17),
        (qx0 + 258, 415,  0.04,  0.14, 64, 18),
        (qx0 + 315, 380,  0.30,  0.22, 60, 17),
        (qx0 + 375, 305,  0.60,  0.28, 54, 15),
        (qx0 + 245, 285, -0.10,  0.18, 50, 13),
    ]
    for idx, (fx, flen, fang, fbend, fw, npairs) in enumerate(fern_specs_ur):
        _paint_pinnate_fern(
            rgb, alpha, hbuf, fx, qy1 - 3, flen, fang, fbend, fw, npairs,
            col_base=deep_jade, col_tip=sun_jade if idx % 2 == 0 else mid_emerald, col_vein=pale_vein,
            z_layer=0.45 + idx * 0.05,
            y_min=qy0 + 10, y_max=qy1, x_min=qx0 + 6, x_max=qx1 - 6,
        )
    # Layer 3: Foreground curving bright-tipped rainforest blades for depth separation
    for i in range(18):
        bx = qx0 + 55 + (i / 17.0) * (Q - 110) + rng.uniform(-14, 14)
        ln = rng.uniform(165, 310)
        ang = ((bx - (qx0 + Q * 0.5)) / (Q * 0.5)) * 0.52 + rng.uniform(-0.22, 0.22)
        _paint_curved_blade(
            rgb, alpha, hbuf, bx, qy1 - 2, ln, ang, bend=ang * 0.55,
            base_w=rng.uniform(9.5, 14.5),
            col_base=mid_emerald, col_tip=sun_jade, col_vein=pale_vein,
            z_layer=0.80 + rng.uniform(0.0, 0.08),
            y_min=qy0 + 10, y_max=qy1, x_min=qx0 + 6, x_max=qx1 - 6,
        )

    # ------------------------------------------------------------------
    # QUADRANT LR (x=512..1024, y=512..1024) — 32-45% OF ALL GRASS!
    # Broad Onderonian Variegated Sword-Grass & Arching Jungle Sedge Clump
    # ------------------------------------------------------------------
    qx0, qx1, qy0, qy1 = Q, S, Q, S
    # Dense multi-tiered broad arching Onderonian rainforest sedge blades (natural lush mound profile!)
    for layer_idx, (n_bl, l_lo, l_hi, w_lo, w_hi, cb, ct, zl) in enumerate([
        (34, 130, 260, 12.0, 19.0, deep_jade, mid_emerald, 0.20),
        (28, 190, 345, 11.5, 18.0, mid_emerald, olive_frond, 0.48),
        (22, 155, 310,  9.5, 15.5, mid_emerald, sun_jade, 0.76),
    ]):
        for i in range(n_bl):
            bx = qx0 + 38 + (i / max(1, n_bl - 1)) * (Q - 76) + rng.uniform(-12, 12)
            # Crown envelope: tallest in middle, cascading gently outward at edges
            rel = (bx - (qx0 + Q * 0.5)) / (Q * 0.45)
            env = 0.72 + 0.34 * max(0.0, 1.0 - rel * rel)
            ln = rng.uniform(l_lo, l_hi) * env
            ang = rel * 0.68 + rng.uniform(-0.24, 0.24)
            _paint_curved_blade(
                rgb, alpha, hbuf, bx, qy1 - 2, ln, ang, bend=ang * 0.52 + rng.uniform(-0.16, 0.16),
                base_w=rng.uniform(w_lo, w_hi),
                col_base=cb, col_tip=ct, col_vein=pale_vein,
                z_layer=zl + rng.uniform(0.0, 0.08),
                y_min=qy0 + 10, y_max=qy1, x_min=qx0 + 6, x_max=qx1 - 6,
            )
    # Tuck 3 small foreground Dxun fern fronds into the sedge base for organic unity
    for fx, flen, fang, fbend, fw in [
        (qx0 + 150, 235, -0.45, -0.25, 44),
        (qx0 + 265, 275,  0.12,  0.22, 48),
        (qx0 + 360, 225,  0.48,  0.26, 42),
    ]:
        _paint_pinnate_fern(
            rgb, alpha, hbuf, fx, qy1 - 3, flen, fang, fbend, fw, 12,
            col_base=deep_jade, col_tip=sun_jade, col_vein=pale_vein,
            z_layer=0.88,
            y_min=qy0 + 10, y_max=qy1, x_min=qx0 + 6, x_max=qx1 - 6,
        )

    # ------------------------------------------------------------------
    # QUADRANT UL (x=0..512, y=0..512) — 6-8% OF ALL GRASS!
    # Tall Iconic Dxunian Rainforest Feather-Fern Plume Arch
    # ------------------------------------------------------------------
    qx0, qx1, qy0, qy1 = 0, Q, 0, Q
    for i in range(24):
        bx = qx0 + 50 + (i / 23.0) * (Q - 100) + rng.uniform(-12, 12)
        ln = rng.uniform(125, 240)
        ang = ((bx - Q * 0.5) / (Q * 0.5)) * 0.55 + rng.uniform(-0.2, 0.2)
        _paint_curved_blade(
            rgb, alpha, hbuf, bx, qy1 - 2, ln, ang, bend=ang * 0.45,
            base_w=rng.uniform(11.0, 16.0),
            col_base=deep_jade, col_tip=mid_emerald, col_vein=sun_jade,
            z_layer=0.20,
            y_min=qy0 + 8, y_max=qy1, x_min=qx0 + 6, x_max=qx1 - 6,
        )
    for idx, (fx, flen, fang, fbend, fw, npairs) in enumerate([
        (qx0 + 150, 360, -0.52, -0.32, 68, 17),
        (qx0 + 225, 445, -0.18, -0.24, 76, 20),
        (qx0 + 288, 450,  0.16,  0.26, 76, 20),
        (qx0 + 355, 365,  0.54,  0.32, 66, 17),
        (qx0 + 256, 375,  0.02, -0.14, 62, 16),
    ]):
        _paint_pinnate_fern(
            rgb, alpha, hbuf, fx, qy1 - 3, flen, fang, fbend, fw, npairs,
            col_base=deep_jade, col_tip=sun_jade if idx % 2 == 1 else olive_frond, col_vein=pale_vein,
            z_layer=0.45 + idx * 0.08,
            y_min=qy0 + 8, y_max=qy1, x_min=qx0 + 6, x_max=qx1 - 6,
        )

    # ------------------------------------------------------------------
    # QUADRANT LL (x=0..512, y=512..1024) — 1-2% OF ALL GRASS!
    # Rare Onderonian Broadleaf Jungle Rosette + Subtle Amber/Crimson Bract
    # ------------------------------------------------------------------
    qx0, qx1, qy0, qy1 = 0, Q, Q, S
    for i in range(26):
        bx = qx0 + 48 + (i / 25.0) * (Q - 96) + rng.uniform(-10, 10)
        rel = (bx - Q * 0.5) / (Q * 0.45)
        ln = rng.uniform(160, 290) * (0.8 + 0.25 * (1.0 - rel * rel))
        ang = rel * 0.65 + rng.uniform(-0.18, 0.18)
        _paint_curved_blade(
            rgb, alpha, hbuf, bx, qy1 - 2, ln, ang, bend=ang * 0.48,
            base_w=rng.uniform(15.0, 23.0),
            col_base=deep_jade, col_tip=mid_emerald if i % 2 == 0 else olive_frond, col_vein=pale_vein,
            z_layer=0.30 + (i % 3) * 0.05,
            y_min=qy0 + 10, y_max=qy1, x_min=qx0 + 6, x_max=qx1 - 6,
        )
    # 2 upright Onderon rainforest ginger/heliconia blossom spikes (warm amber-crimson bracts!)
    for sx, sh, sang in [(qx0 + 215, 365, -0.14), (qx0 + 298, 335, 0.16)]:
        _paint_curved_blade(
            rgb, alpha, hbuf, sx, qy1 - 4, sh, sang, bend=sang * 0.25,
            base_w=7.5, col_base=deep_jade, col_tip=olive_frond, col_vein=pale_vein, z_layer=0.68,
            y_min=qy0 + 10, y_max=qy1, x_min=qx0 + 6, x_max=qx1 - 6,
        )
        # Layered warm amber & muted Iziz crimson floral bracts crowning the stalk
        tip_x = sx + math.sin(sang) * sh * 0.78
        tip_y = (qy1 - 4) - math.cos(sang) * sh * 0.78
        for k in range(5):
            by = tip_y - k * 19.0
            bx = tip_x + math.sin(sang) * k * 14.0
            for side in (-1.0, 1.0):
                _paint_curved_blade(
                    rgb, alpha, hbuf, bx, by, 44.0 - k * 4.5, sang + side * 0.55, bend=side * 0.18,
                    base_w=12.5 - k * 1.2,
                    col_base=crimson_bract, col_tip=amber_bract, col_vein=pale_vein,
                    z_layer=0.78 + k * 0.02,
                    y_min=qy0 + 10, y_max=qy1, x_min=qx0 + 6, x_max=qx1 - 6,
                )

    # Organic micro-texture & chlorophyll grain over opaque pixels
    grain = periodic_noise(S, seed + 77, 16.0, 180.0, 1.25) - 0.5
    rgb = np.clip(rgb + grain[:, :, None] * 14.0, 18.0, max_rgb)
    rgb = dilate_cutout_rgb(rgb, alpha, passes=10)
    return np.clip(rgb, 0.0, max_rgb).astype(np.uint8), alpha


# ------------------------------------------------------------------------------
# 1B. Dxunian Mossy Rainforest Floor Soil & Turf (`{room}__dan_grss.png`)
# ------------------------------------------------------------------------------

def _render_dxun_soil_turf(seed: int) -> np.ndarray:
    """
    1024x1024 seamless Dxunian/Onderonian rainforest planter bed floor:
    damp volcanic forest humus, pillowy velvety emerald moss cushions, fallen fern pinnae,
    broadleaf jungle groundcover rosettes, cedar-bark litter & layered emerald-jade turf.
    """
    S = 1024
    rng = np.random.default_rng(seed)
    macro = periodic_noise(S, seed + 1, 2.0, 14.0, 1.65)
    clump = periodic_noise(S, seed + 2, 10.0, 76.0, 1.25)
    moss_n = periodic_noise(S, seed + 3, 3.0, 22.0, 1.50)
    grit = periodic_noise(S, seed + 4, 48.0, 320.0, 0.90) - 0.5
    humus_n = periodic_noise(S, seed + 5, 2.0, 16.0, 1.58)

    # Damp volcanic humus pockets vs plush pillowy Dxun emerald-jade moss mounds
    humus_m = np.clip((0.39 - humus_n) * 3.6, 0.0, 1.0)
    moss_m = np.clip((moss_n - 0.46) * 2.9, 0.0, 1.0) * (1.0 - humus_m * 0.75)
    bark_speck = np.clip((periodic_noise(S, seed + 6, 40.0, 280.0, 0.92) - 0.76) * 4.5, 0.0, 1.0)

    rgb = np.empty((S, S, 3), dtype=np.float32)
    rgb[:, :, 0] = 24.0 + macro * 14.0 + clump * 10.0 + grit * 12.0
    rgb[:, :, 1] = 36.0 + macro * 22.0 + clump * 16.0 + grit * 14.0
    rgb[:, :, 2] = 22.0 + macro * 10.0 + clump * 8.0 + grit * 9.0

    # Deep volcanic rainforest loam/humus pockets
    humus_col = np.array([30.0, 24.0, 17.0], dtype=np.float32)[None, None, :] + grit[:, :, None] * 14.0
    # Velvety cool-emerald Dxun bryophyte moss cushions
    moss_col = np.array([24.0, 62.0, 34.0], dtype=np.float32)[None, None, :] + clump[:, :, None] * 14.0
    rgb = rgb * (1.0 - humus_m[:, :, None] * 0.78) + humus_col * (humus_m[:, :, None] * 0.78)
    rgb = rgb * (1.0 - moss_m[:, :, None] * 0.62) + moss_col * (moss_m[:, :, None] * 0.62)
    # Warm Onderon cedar-bark mulch & dark volcanic pebbles
    rgb += bark_speck[:, :, None] * np.array([26.0, 16.0, 8.0], dtype=np.float32)

    h = 0.28 + macro * 0.14 + clump * 0.10 + grit * 0.07 - humus_m * 0.11 + moss_m * 0.11

    # Vectorized dense rainforest turf blades + fallen mossy fern wisps (95k curved blades)
    b_tint = np.ones((S, S, 3), dtype=np.float32)
    b_tint[:, :, 0] = 1.0 - moss_m * 0.18 - humus_m * 0.18
    b_tint[:, :, 1] = 1.0 + moss_m * 0.16 - humus_m * 0.20
    b_tint[:, :, 2] = 1.0 + moss_m * 0.10 - humus_m * 0.15

    for count, lmin, lmax, c_lo, c_hi, h_add, h_thin in (
        (36000, 10, 24, (16, 36, 20), (28, 56, 30), 0.10, 0.35),
        (36000,  9, 21, (26, 56, 30), (46, 82, 42), 0.20, 0.62),
        (24000,  7, 17, (44, 78, 40), (74, 104, 52), 0.30, 0.78),
    ):
        x0 = rng.uniform(0.0, S, size=count).astype(np.float32)
        y0 = rng.uniform(0.0, S, size=count).astype(np.float32)
        keep = rng.random(count) < (1.0 - humus_m[y0.astype(np.int32) % S, x0.astype(np.int32) % S] * h_thin)
        x0, y0 = x0[keep], y0[keep]
        nk = len(x0)
        ang = rng.uniform(0.0, math.tau, size=nk).astype(np.float32)
        length = rng.uniform(float(lmin), float(lmax), size=nk).astype(np.float32)
        bend = rng.uniform(-0.50, 0.50, size=nk).astype(np.float32)
        tint = rng.uniform(0.0, 1.0, size=nk).astype(np.float32)
        dx, dy = np.cos(ang) * length, np.sin(ang) * length
        px, py = -dy * bend, dx * bend
        c0 = np.array(c_lo, dtype=np.float32)
        c1 = np.array(c_hi, dtype=np.float32)
        cols = (c0[None, :] * (1.0 - tint[:, None]) + c1[None, :] * tint[:, None]) * b_tint[y0.astype(np.int32) % S, x0.astype(np.int32) % S]
        for k in range(7):
            t = k / 6.0
            bx = (x0 + dx * t + px * (t * t)).astype(np.int32) % S
            by = (y0 + dy * t + py * (t * t)).astype(np.int32) % S
            st = 0.65 + 0.45 * t
            rgb[by, bx] = cols * st
            h[by, bx] = np.maximum(h[by, bx], 0.30 + h_add * (0.45 + 0.55 * t))
            if k < 4:
                bx2 = (bx + 1) % S
                rgb[by, bx2] = cols * (st * 0.88)

    # Scatter 85 crisp broadleaf forest-floor creeping rosette clusters & small fallen fern fronds!
    dummy_a = np.full((S, S), 255, dtype=np.uint8)
    py_rng = random.Random(seed + 41)
    for _ in range(75):
        cx = py_rng.uniform(0, S)
        cy = py_rng.uniform(0, S)
        if humus_m[int(cy) % S, int(cx) % S] > 0.65:
            continue
        n_l = py_rng.randint(4, 6)
        base_ang = py_rng.uniform(0, math.tau)
        for li in range(n_l):
            ang = base_ang + (li / n_l) * math.tau + py_rng.uniform(-0.22, 0.22)
            _paint_curved_blade(
                rgb, dummy_a, h, cx, cy, py_rng.uniform(16.0, 28.0), ang,
                bend=py_rng.uniform(-0.25, 0.25), base_w=py_rng.uniform(5.0, 8.5),
                col_base=(22, 48, 26), col_tip=(46, 86, 44), col_vein=(74, 110, 62),
                z_layer=0.62, wrap_x=True,
            )

    shaded = height_shade_organic(rgb, h.astype(np.float32), bump_strength=18.0, ao_strength=0.46, spec_strength=0.05, max_rgb=178.0)
    return shaded.astype(np.uint8)


# ------------------------------------------------------------------------------
# 1C. Onderon/Dxun Botanical Understory Shrub & Orchid Strips (`*flwr.png`)
# ------------------------------------------------------------------------------

def _render_dxun_understory_strips(seed: int) -> tuple[np.ndarray, np.ndarray]:
    """
    1024x1024 4-band botanical understory shrub & Onderonian orchid strips (`tel_flwr` / `dan_flwr`).
    Replaces noisy circle-dot flowers with crisp vector-SDF Dxun pinnate ferns, broad veined
    rainforest foliage, and restrained natural Onderonian star-orchids & warm jungle bracts!
    """
    S = 1024
    rng = random.Random(seed)
    rgb = np.zeros((S, S, 3), dtype=np.float32)
    alpha = np.zeros((S, S), dtype=np.uint8)
    hbuf = np.zeros((S, S), dtype=np.float32)

    # 4 horizontal bands (256px tall each, seamlessly wrapped in X!)
    # Row 0 (0..256):   Iziz Royal Plum-Violet Orchids in deep emerald ferns
    # Row 1 (256..512): Onderon Crimson-Russet Rainforest Blooms in dark jade foliage
    # Row 2 (512..768): Warm Amber-Ochre Jungle Blossoms & rich mossy-emerald ferns (used by Plane07/12/14/17!)
    # Row 3 (768..1024): Pure dense Dxun sword-fern & tropical sedge frond bank
    bands = [
        (0, 256,   ((118, 68, 146), (154, 102, 178), (188, 166, 98)),  56),
        (256, 512, ((142, 46, 44),  (178, 76, 62),   (194, 164, 88)),  56),
        (512, 768, ((156, 118, 38), (186, 152, 62),  (196, 180, 104)), 44),
        (768, 1024, None, 0),
    ]

    for y0, y1, orchid_pal, n_orchids in bands:
        bh = y1 - y0
        # 1. Back layer: dense dark-emerald tropical sedge & broad rainforest leaves (wrap_x=True!)
        for i in range(68):
            bx = (i / 68.0) * S + rng.uniform(-10, 10)
            env = 0.78 + 0.22 * math.sin((bx / S) * math.tau * 3.0 + y0 * 0.01)
            ln = rng.uniform(bh * 0.48, bh * 0.86) * env
            ang = rng.uniform(-0.62, 0.62)
            _paint_curved_blade(
                rgb, alpha, hbuf, bx, y1 - 1, ln, ang, bend=ang * 0.42 + rng.uniform(-0.15, 0.15),
                base_w=rng.uniform(11.0, 19.0),
                col_base=(20, 42, 22), col_tip=(40, 74, 36), col_vein=(68, 98, 52),
                z_layer=0.22 + rng.uniform(0.0, 0.08),
                wrap_x=True, y_min=y0 + 6, y_max=y1,
            )
        # 2. Mid layer: 16 sweeping serrated Dxun pinnate fern fronds spanning each band seamlessly!
        for i in range(16):
            fx = (i + 0.5) * (S / 16.0) + rng.uniform(-16, 16)
            env = 0.80 + 0.20 * math.sin((fx / S) * math.tau * 3.0 + y0 * 0.01)
            flen = rng.uniform(bh * 0.68, bh * 0.90) * env
            fang = rng.uniform(-0.55, 0.55)
            _paint_pinnate_fern(
                rgb, alpha, hbuf, fx, y1 - 2, flen, fang, bend=fang * 0.36,
                frond_w=rng.uniform(34.0, 48.0), n_pairs=12,
                col_base=(24, 52, 26), col_tip=(58, 98, 46), col_vein=(86, 122, 64),
                z_layer=0.48 + (i % 3) * 0.06,
                wrap_x=True, y_min=y0 + 6, y_max=y1,
            )
        # 3. Foreground curved jade sword blades
        for i in range(36):
            bx = (i / 36.0) * S + rng.uniform(-12, 12)
            ln = rng.uniform(bh * 0.40, bh * 0.78)
            ang = rng.uniform(-0.58, 0.58)
            _paint_curved_blade(
                rgb, alpha, hbuf, bx, y1 - 1, ln, ang, bend=ang * 0.5,
                base_w=rng.uniform(8.0, 14.0),
                col_base=(32, 62, 30), col_tip=(68, 108, 48), col_vein=(98, 134, 70),
                z_layer=0.74,
                wrap_x=True, y_min=y0 + 6, y_max=y1,
            )
        # 4. Crisp 5-petal Onderonian rainforest star-orchids anchored directly onto foliage (ZERO floating flowers!)
        if orchid_pal is not None:
            c_out, c_in, c_th = orchid_pal
            placed_orchids = 0
            for _ in range(n_orchids * 5):
                if placed_orchids >= n_orchids:
                    break
                cx = rng.uniform(0, S)
                cy = rng.uniform(y0 + bh * 0.28, y0 + bh * 0.80)
                if alpha[int(cy) % S, int(cx) % S] < 180:
                    continue
                rad = rng.uniform(8.5, 15.5)
                _paint_onderon_orchid(
                    rgb, alpha, hbuf, cx, cy, rad, rng.uniform(0, math.tau),
                    c_out, c_in, c_th, z_layer=0.90, n_petals=5,
                    wrap_x=True, y_min=y0 + 6, y_max=y1,
                )
                placed_orchids += 1

    shaded = height_shade_organic(rgb, np.clip(hbuf, 0.0, 1.0), bump_strength=11.0, ao_strength=0.30, spec_strength=0.04, max_rgb=192.0)
    shaded = dilate_cutout_rgb(shaded, alpha, passes=10)
    return np.clip(shaded, 0.0, 192.0).astype(np.uint8), alpha


# ------------------------------------------------------------------------------
# 1D. Deep-Jade Dxunian Lotus Water-Lily Pads (`*nelp.png`)
# ------------------------------------------------------------------------------

def _render_dxun_lilypads(seed: int) -> tuple[np.ndarray, np.ndarray]:
    """1024x1024 lush deep-jade Dxunian water-lily pads matching exact vanilla pad slots + 3 subtle lotus buds."""
    S = 1024
    yy, xx = np.mgrid[0:S, 0:S].astype(np.float32) / S
    rgb = np.zeros((S, S, 3), dtype=np.float32)
    alpha = np.zeros((S, S), dtype=np.uint8)
    h = np.full((S, S), 0.30, dtype=np.float32)
    vein_noise = periodic_noise(S, seed + 2, 12.0, 96.0, 1.35) - 0.5
    mottle = periodic_noise(S, seed + 3, 4.0, 36.0, 1.50) - 0.5

    pads = [
        (0.11, 0.22, 0.085, 225.0, -4.0),
        (0.28, 0.35, 0.092, 130.0, -6.0),
        (0.41, 0.30, 0.088, 310.0, 2.0),
        (0.76, 0.16, 0.088, 45.0, -2.0),
        (0.87, 0.32, 0.070, 210.0, -5.0),
        (0.62, 0.32, 0.088, 25.0, 3.0),
        (0.23, 0.57, 0.102, 275.0, -3.0),
        (0.12, 0.77, 0.082, 290.0, 4.0),
        (0.28, 0.90, 0.076, 330.0, -1.0),
        (0.89, 0.65, 0.085, 195.0, 2.0),
        (0.71, 0.48, 0.145, 220.0, -4.0),
        (0.49, 0.49, 0.138, 175.0, 5.0),
        (0.62, 0.74, 0.162, 228.0, 3.0),
    ]
    for idx, (cx, cy, rad, notch_deg, tone) in enumerate(pads):
        dx = xx - cx
        dy = yy - cy
        r = np.sqrt(dx * dx + dy * dy)
        ang = np.arctan2(dy, dx)
        scallop = 1.0 + 0.032 * np.sin(ang * 7.0 + idx * 1.7) + 0.020 * np.cos(ang * 13.0 + idx)
        r_eff = r / (rad * scallop)
        notch_rad = math.radians(notch_deg)
        dang = np.abs(np.arctan2(np.sin(ang - notch_rad), np.cos(ang - notch_rad)))
        notch_w = 0.24 + 0.16 * np.clip(r_eff, 0.0, 1.0)
        in_notch = (dang < notch_w) & (r_eff > 0.08)
        in_pad = (r_eff <= 1.0) & (~in_notch)
        sh_mask = (r_eff <= 1.07) & (~in_notch) & (alpha > 128) & (~in_pad)
        rgb[sh_mask] *= 0.64

        veins = np.power(np.clip(0.5 + 0.5 * np.cos(ang * 18.0 + vein_noise * 2.4), 0.0, 1.0), 4.0)
        rim = np.clip((r_eff - 0.82) / 0.18, 0.0, 1.0)
        center_dimple = np.exp(-((r_eff) / 0.18) ** 2)
        pad_h = 0.52 + 0.07 * rim - 0.08 * center_dimple + 0.05 * veins * (1.0 - rim) + mottle * 0.03
        # Deeper mossy-emerald Dxunian aquatic jade with subtle bronze-plum curled outer rim
        pr = 42.0 + tone + mottle * 14.0 + veins * 16.0 + rim * 34.0 - center_dimple * 12.0
        pg = 84.0 + tone + mottle * 18.0 + veins * 22.0 - rim * 16.0 - center_dimple * 16.0
        pb = 48.0 + tone * 0.6 + mottle * 10.0 + veins * 10.0 - rim * 8.0 - center_dimple * 10.0
        rgb[:, :, 0] = np.where(in_pad, pr, rgb[:, :, 0])
        rgb[:, :, 1] = np.where(in_pad, pg, rgb[:, :, 1])
        rgb[:, :, 2] = np.where(in_pad, pb, rgb[:, :, 2])
        h = np.where(in_pad, pad_h, h)
        alpha = np.where(in_pad, 255, alpha).astype(np.uint8)

    # 3 subtle Onderonian ivory-amber water-lotus blossoms resting on the largest lily pads
    for lx, ly, lrad, rot in [(0.49, 0.49, 28.0, 0.4), (0.62, 0.74, 32.0, 1.9), (0.71, 0.48, 25.0, 3.1)]:
        _paint_onderon_orchid(
            rgb, alpha, h, lx * S, ly * S, lrad, rot,
            (172, 134, 152), (188, 174, 150), (190, 158, 72), z_layer=0.88, n_petals=7,
        )

    shaded = height_shade_organic(rgb, h.astype(np.float32), bump_strength=17.0, ao_strength=0.38, spec_strength=0.12, max_rgb=192.0)
    shaded = dilate_cutout_rgb(shaded, alpha, passes=10)
    return np.clip(shaded, 0.0, 192.0).astype(np.uint8), alpha


def build_all_textures(pack_dir: Path) -> None:
    ovr = pack_dir / "textures" / "overrides"
    ovr.mkdir(parents=True, exist_ok=True)

    # 1. Room-scoped dynamic swaying grass atlases calibrated to exact ARE Grass_Emissive!
    #    - 203tel Grass_Emissive = (0.318, 0.510, 0.176): rich emerald lift, modest blue boost
    #    - 204tel Grass_Emissive = (0.275, 0.443, 0.090): strong cool-jade/blue lift + brighter value
    #    - 220tel / 221tel Grass_Emissive = (0.235, 0.157, 0.075): siege-lighting emerald boost
    grass_profiles = [
        ("203tell__grass", 701, (0.94, 1.04, 1.24)),
        ("204telc__grass", 702, (0.98, 1.12, 1.38)),
        ("220telf__grass", 703, (0.92, 1.25, 1.38)),
        ("221tela__grass", 704, (0.92, 1.25, 1.38)),
    ]
    for stem, seed, boost in grass_profiles:
        rgb, a = _render_dxun_grass_atlas(seed, boost)
        out = ovr / f"{stem}.png"
        write_png_u8(out, np.dstack([rgb, a]))
        print(f"  [TEX] {out.name:28s} | {out.stat().st_size / 1024:6.1f} KB (RGBA 1024x1024)")

    # 2. Room-scoped Dxunian mossy volcanic humus & turf soil beds
    soil = _render_dxun_soil_turf(seed=710)
    for room in ("203tell", "204telc", "220telf", "221tela"):
        out = ovr / f"{room}__dan_grss.png"
        write_png_u8(out, soil)
        print(f"  [TEX] {out.name:28s} | {out.stat().st_size / 1024:6.1f} KB (RGB  1024x1024)")

    # 3. Room-scoped Onderonian/Dxunian botanical shrub & orchid strips
    flwr_rgb, flwr_a = _render_dxun_understory_strips(seed=720)
    flwr_rgba = np.dstack([flwr_rgb, flwr_a])
    for stem in ("203tell__tel_flwr", "204telc__dan_flwr", "220telf__dan_flwr", "221tela__dan_flwr"):
        out = ovr / f"{stem}.png"
        write_png_u8(out, flwr_rgba)
        print(f"  [TEX] {out.name:28s} | {out.stat().st_size / 1024:6.1f} KB (RGBA 1024x1024)")

    # 4. Room-scoped Dxunian lotus water-lily pads
    nelp_rgb, nelp_a = _render_dxun_lilypads(seed=730)
    nelp_rgba = np.dstack([nelp_rgb, nelp_a])
    for stem in ("203tell__tel_nelp", "204telc__dan_nelp", "220telf__dan_nelp", "221tela__dan_nelp"):
        out = ovr / f"{stem}.png"
        write_png_u8(out, nelp_rgba)
        print(f"  [TEX] {out.name:28s} | {out.stat().st_size / 1024:6.1f} KB (RGBA 1024x1024)")


# ==============================================================================
# PART 2: ULTRA-LEAN 3D PBR DXUNIAN / ONDERONIAN FLORA & ITHORIAN TERRAFORMING
#         (Runs inside Blender 4.5 — closed-manifold, zero red backfaces, lean!)
# ==============================================================================

# Millimeter-verified, obstacle-free exterior atrium bed placements
# Format: (dx, dy, dz, yaw_deg, scale, kind) relative to bed anchor offset
BED_BED1_ANCHOR = (156.20, -5.88, 0.0)
BED_BED1 = [
    (+1.529, +0.033, +0.033, 347.4, 0.96, "fern"),
    (+0.775, +1.001, +0.043, 301.4, 1.14, "broadleaf"),
    (+0.577, -0.465, +0.045,  68.3, 0.94, "bromeliad"),
    (-3.624, -0.216, +0.032,  38.9, 1.07, "fern"),
    (-5.666, +0.524, +0.030, 269.3, 1.09, "broadleaf"),
    (-6.639, -0.665, +0.059, 138.9, 1.13, "fern"),
    (-1.132, -0.682, +0.075,   8.2, 0.92, "fern"),
    (-4.540, +0.456, +0.026, 190.7, 0.88, "bromeliad"),
    (-4.272, -1.180, +0.022, 193.0, 1.01, "fern"),
    (-0.927, +0.427, +0.002, 298.9, 0.92, "fern"),
    (-5.396, -1.047, +0.083, 238.5, 0.92, "broadleaf"),
    (+2.572, +0.315, +0.038, 226.9, 1.13, "fern"),
    (+2.066, +1.268, +0.066, 202.0, 0.92, "bromeliad"),
    (+2.344, -0.764, +0.050, 117.0, 1.12, "broadleaf"),
    (+3.174, +1.213, +0.069,  25.3, 1.00, "fern"),
    (+4.864, +1.233, +0.045, 269.5, 0.91, "fern"),
]

BED_BED2_ANCHOR = (179.84, -5.90, 0.0)
BED_BED2 = [
    (-0.396, -0.791, +0.315, 176.3, 0.84, "fern"),
    (+0.331, +0.084, +0.415, 322.2, 0.97, "broadleaf"),
    (-1.784, -0.859, +0.210, 154.6, 0.98, "bromeliad"),
    (-3.746, -1.040, +0.040,  87.4, 0.90, "fern"),
    (-5.334, +0.620, +0.043,  80.4, 0.94, "broadleaf"),
    (-3.031, +0.600, +0.103, 192.2, 0.98, "fern"),
    (-0.867, +0.894, +0.478, 101.1, 1.05, "fern"),
    (-5.032, -0.603, +0.052, 260.5, 0.84, "bromeliad"),
    (+0.273, +1.050, +0.341,  99.1, 0.96, "fern"),
    (-4.073, +0.779, +0.048, 159.1, 0.94, "fern"),
    (-1.812, +0.339, +0.341,  42.9, 0.93, "broadleaf"),
    (+2.874, -0.807, +0.425, 216.4, 1.04, "fern"),
    (+4.600, -0.319, +0.886, 167.4, 0.84, "bromeliad"),
    (+1.820, -0.246, +0.234,  32.7, 1.00, "broadleaf"),
    (+6.120, +1.020, +0.137,  58.5, 0.98, "fern"),
    (-2.865, -0.491, +0.102, 323.2, 0.88, "fern"),
    (+5.974, -0.765, +0.477, 145.4, 0.90, "broadleaf"),
    (+4.821, +1.020, +0.365, 159.5, 0.94, "bromeliad"),
]

# Bed 3 is 100% identical between 203tell/220telf (anchor 199.08, -5.90) and 204telc/221tela (anchor 56.96, -1.43)
BED_BED3_ANCHOR = (199.08, -5.90, 0.0)
BED_BED3 = [
    (+4.736, +0.511, +0.329, 174.7, 0.98, "fern"),
    (-3.604, -0.071, +0.023, 144.0, 0.88, "broadleaf"),
    (-4.430, -0.911, +0.045, 138.9, 1.00, "bromeliad"),
    (+4.655, -0.597, +0.207, 276.8, 0.93, "fern"),
    (-3.879, +0.920, +0.009, 319.6, 0.94, "broadleaf"),
    (-6.102, -0.700, +0.286, 223.5, 1.02, "fern"),
    (-6.553, +0.357, +0.200, 223.7, 1.02, "fern"),
    (+6.137, +0.490, +0.198, 103.3, 1.08, "bromeliad"),
    (+5.629, -1.040, +0.101, 182.0, 0.94, "fern"),
    (+6.950, -0.809, -0.004, 271.9, 0.98, "fern"),
    (-5.177, +1.020, +0.132, 140.6, 0.89, "broadleaf"),
    (+6.980, +0.612, +0.044,   8.5, 0.96, "fern"),
    (-2.465, +0.826, -0.005,  24.0, 1.04, "bromeliad"),
    (+3.250, -1.020, -0.026,  79.9, 1.02, "broadleaf"),
    (-2.278, -1.020, +0.033,  42.2, 0.98, "fern"),
    (+3.292, +1.040, +0.040, 264.0, 0.96, "fern"),
]

BED_BED4_ANCHOR = (218.71, -5.90, 0.0)
BED_BED4 = [
    (+4.274, -0.751, +0.288, 292.6, 1.08, "fern"),
    (-0.230, -0.335, +0.039, 158.0, 0.97, "broadleaf"),
    (-1.009, +0.683, +0.052, 195.0, 0.96, "bromeliad"),
    (+4.281, +0.391, +0.406, 297.1, 0.86, "fern"),
    (+1.764, -0.842, +0.084,  47.1, 0.95, "broadleaf"),
    (+1.846, +1.040, +0.074, 239.6, 0.87, "fern"),
    (+0.629, -1.060, +0.056, 263.0, 1.02, "fern"),
    (+3.167, +0.878, +0.111,  59.8, 0.86, "bromeliad"),
    (+2.350, +0.118, +0.048, 120.8, 1.04, "fern"),
    (+0.259, +1.060, +0.047, 150.8, 0.95, "fern"),
    (+3.058, -1.060, +0.085, 140.8, 0.85, "broadleaf"),
    (+5.476, -0.768, +0.561, 354.0, 0.97, "fern"),
    (-2.740, -1.050, +0.067, 269.8, 0.96, "bromeliad"),
    (+5.452, +0.705, +0.732, 174.7, 1.08, "broadleaf"),
    (+7.040, +0.900, +0.361,  21.5, 1.02, "fern"),
    (-2.183, -0.203, +0.036,   3.8, 0.88, "fern"),
]

BED_WEST_ANCHOR = (35.06, -1.43, 0.0)
BED_WEST = [
    (-1.665, -0.702, +0.261, 247.7, 0.98, "fern"),
    (-0.687, +0.406, +0.199, 112.9, 0.99, "broadleaf"),
    (-3.161, -0.327, +0.378, 268.8, 0.94, "bromeliad"),
    (-3.382, +0.998, +0.417, 342.7, 0.97, "fern"),
    (-2.076, +1.040, +0.337, 156.0, 0.98, "broadleaf"),
    (-2.553, -1.060, +0.182,  83.4, 0.98, "fern"),
    (+3.032, +1.040, +0.376, 275.4, 0.98, "fern"),
    (+0.967, -0.140, +0.497, 275.7, 1.04, "bromeliad"),
    (+1.785, -0.978, +0.686,  78.8, 0.98, "fern"),
    (+0.275, -1.040, +0.205, 289.8, 1.02, "fern"),
    (+4.210, +1.040, +0.166, 241.8, 0.98, "broadleaf"),
    (+2.798, -0.107, +0.925, 156.8, 1.02, "fern"),
    (+4.135, -0.233, +0.535, 304.4, 1.00, "bromeliad"),
    (-4.087, -1.040, +0.106, 268.8, 1.04, "broadleaf"),
]


# ==============================================================================
# PART 2A: 1024x1024 ALPHA-CUTOUT BOTANICAL LEAFLET CARD GENERATORS (`MASK`)
# ==============================================================================

def _paint_card_leaflet(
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
    serration: float = 0.08,
    serr_freq: float = 10.0,
    rough_base: float = 0.78,
    tip_weath: tuple[float, float, float] | None = None,
) -> None:
    """High-resolution analytical botanical leaflet / pinna / bract painter (float32 0..1 RGB)."""
    H, W = alpha.shape
    dx = math.sin(angle_rad) * length
    dy = -math.cos(angle_rad) * length
    px = -dy * bend
    py = dx * bend
    n_seg = 12
    ts = np.linspace(0.0, 1.0, n_seg + 1, dtype=np.float32)
    cx = x0 + dx * ts + px * (ts * ts)
    cy = y0 + dy * ts + py * (ts * ts)

    pad = half_w_max + 6.0
    bx0 = max(2, int(math.floor(float(cx.min()) - pad)))
    bx1 = min(W - 2, int(math.ceil(float(cx.max()) + pad)))
    by0 = max(2, int(math.floor(float(cy.min()) - pad)))
    by1 = min(H - 2, int(math.ceil(float(cy.max()) + pad)))
    if bx1 <= bx0 or by1 <= by0:
        return

    yy, xx = np.meshgrid(
        np.arange(by0, by1, dtype=np.float32),
        np.arange(bx0, bx1, dtype=np.float32),
        indexing="ij",
    )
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
    env = np.sin(np.clip(best_t, 0.0, 1.0) ** shape_power * math.pi * 0.94 + 0.14)
    tip_taper = np.clip((1.0 - best_t) * 3.0, 0.0, 1.0) ** 0.58
    serr = 1.0 + serration * np.sin(best_t * math.tau * serr_freq) * np.clip(best_t * 3.5, 0.0, 1.0) * np.clip((1.0 - best_t) * 3.5, 0.0, 1.0)
    hw = np.maximum(0.8, half_w_max * env * tip_taper * serr)

    inside = dist <= hw + 1.2
    if not np.any(inside):
        return

    cov = np.clip((hw - dist) / 1.4 + 0.5, 0.0, 1.0)
    a_u8 = np.clip(cov * 255.0, 0.0, 255.0).astype(np.uint8)
    u_lat = np.clip(dist / np.maximum(hw, 0.5), 0.0, 1.0)

    midrib = np.exp(-((u_lat * 6.8) ** 2)) * (1.0 - best_t * 0.35)
    lat_phase = (best_t * 11.0 - u_lat * 2.4) % 1.0
    lat_vein = np.exp(-(((lat_phase - 0.5) * 14.0) ** 2)) * (1.0 - u_lat * 0.80) * np.clip(best_t * 3.0, 0.0, 1.0)
    vein = np.clip(midrib * 0.90 + lat_vein * 0.48, 0.0, 1.0)

    fold = 0.91 + 0.11 * best_side * (1.0 - u_lat * 0.45)
    root_sh = 0.78 + 0.26 * np.clip(best_t * 1.4, 0.0, 1.0)
    grad = np.clip(best_t ** 0.85, 0.0, 1.0)

    c0 = np.array(col_base, dtype=np.float32)
    c1 = np.array(col_tip, dtype=np.float32)
    cv = np.array(col_vein, dtype=np.float32)
    l_rgb = (c0[None, None, :] * (1.0 - grad[:, :, None]) + c1[None, None, :] * grad[:, :, None]) * (fold * root_sh)[:, :, None]
    l_rgb = l_rgb * (1.0 - vein[:, :, None] * 0.40) + cv[None, None, :] * (vein[:, :, None] * 0.40)
    if tip_weath is not None:
        tw_m = np.clip((best_t - 0.74) * 3.6, 0.0, 1.0) * (0.45 + 0.55 * u_lat) * 0.36
        cw = np.array(tip_weath, dtype=np.float32)
        l_rgb = l_rgb * (1.0 - tw_m[:, :, None]) + cw[None, None, :] * tw_m[:, :, None]

    l_h = z_layer + 0.065 * (1.0 - u_lat * u_lat) + 0.05 * vein + 0.025 * best_t
    l_ao = np.clip(0.74 + 0.24 * best_t - 0.08 * (1.0 - u_lat), 0.52, 1.0)
    l_rough = np.clip(rough_base + 0.06 * (1.0 - best_t) - 0.05 * vein, 0.64, 0.90)

    cur_a = alpha[by0:by1, bx0:bx1]
    cur_h = hbuf[by0:by1, bx0:bx1]
    write_m = inside & ((l_h >= cur_h - 0.015) | (cur_a < 128))
    if not np.any(write_m):
        return
    eff = np.where(cur_a < 16, np.where(write_m, 1.0, 0.0), np.where(write_m, cov, 0.0))
    rgb[by0:by1, bx0:bx1] = rgb[by0:by1, bx0:bx1] * (1.0 - eff[:, :, None]) + l_rgb * eff[:, :, None]
    alpha[by0:by1, bx0:bx1] = np.maximum(cur_a, np.where(write_m, a_u8, 0)).astype(np.uint8)
    hbuf[by0:by1, bx0:bx1] = np.where(write_m & (a_u8 > 96), l_h, cur_h)
    ao_buf[by0:by1, bx0:bx1] = np.where(write_m & (a_u8 > 96), l_ao, ao_buf[by0:by1, bx0:bx1])
    rough_buf[by0:by1, bx0:bx1] = np.where(write_m & (a_u8 > 96), l_rough, rough_buf[by0:by1, bx0:bx1])


def _finalize_mask_card(
    rgb: np.ndarray,
    alpha: np.ndarray,
    hbuf: np.ndarray,
    ao_buf: np.ndarray,
    rough_buf: np.ndarray,
    seed: int,
    rough_default: float = 0.78,
    normal_strength: float = 3.4,
    alpha_cutoff: float = 0.45,
) -> dict:
    """Applies organic micro-grain, 14-pass RGB alpha-bleed dilation, crisp veined normal & matte ORM."""
    from build_env_pbr_lib import dilate_cutout_rgb as _dilate, fbm, height_to_normal

    S = alpha.shape[0]
    grain = fbm(S, S, seed, 4) - 0.5
    rgb = np.clip(rgb + grain[:, :, None] * 0.04, 0.02, 0.68)

    nrm_raw = height_to_normal(np.clip(hbuf, 0.0, 1.0), strength=normal_strength)
    nrm_dil = _dilate(nrm_raw, alpha, passes=4)
    near_n = alpha > 8
    for _ in range(3):
        near_n = (
            near_n
            | np.roll(near_n, 1, axis=0) | np.roll(near_n, -1, axis=0)
            | np.roll(near_n, 1, axis=1) | np.roll(near_n, -1, axis=1)
        )
    flat_n = np.array([0.5, 0.5, 1.0], dtype=np.float32)
    nrm = np.where(near_n[:, :, None], nrm_dil, flat_n[None, None, :])

    rgb_dil = _dilate(rgb, alpha, passes=14)
    alb = np.dstack([np.clip(rgb_dil * 255.0, 0, 255).astype(np.uint8), alpha])

    orm = np.zeros((S, S, 3), dtype=np.uint8)
    orm[:, :, 0] = np.clip(np.where(near_n, ao_buf, 0.85) * 255.0, 0, 255).astype(np.uint8)
    orm[:, :, 1] = np.clip(np.where(near_n, rough_buf, rough_default) * 255.0, 0, 255).astype(np.uint8)
    orm[:, :, 2] = 0
    return dict(
        albedo=alb,
        normal=np.clip(nrm * 255.0, 0, 255).astype(np.uint8),
        orm=orm,
        alpha_mode="MASK",
        alpha_cutoff=alpha_cutoff,
        double_sided=True,
    )


# Canonical 204tel.lyt door positions (ALL 13 doors!) & Ithorian Compound NPC spawns for hard clearance assertions
DOORS_204TEL: list[tuple[str, float, float]] = [
    ("Door_02", -72.2820,  -0.6925),
    ("Door_14", -43.7635, -20.1431),
    ("Door_04", -61.2435, +16.7274),
    ("Door_05", -44.4172, +16.7274),
    ("Door_03", -71.4278, +16.7274),
    ("Door_13", -61.2435,  +7.9548),
    ("Door_25", -43.7498, -37.6294),
    ("Door_26", -64.4983, -37.6294),
    ("Door_27", -77.1292, -37.6294),
    ("Door_29", -60.6311, -51.4141),
    ("Door_30", -26.0703, -41.6716),
    ("Door_28", -68.5702, -24.4818),
    ("Door_24", -22.1228, -37.6294),
]

CREATURES_204TEL_ITH: list[tuple[str, float, float]] = [
    ("c_ithorian001_a", -41.24, -53.21),
    ("c_ithorian001_b", -35.27, -55.51),
    ("c_ithorian001_c", -37.72, -42.20),
    ("c_ithorian001_d", -51.23, -42.60),
    ("c_ithorian001_e", -49.36, -56.87),
    ("c_ithorian002",   -59.96, -23.80),
    ("c_ithorian003",   -43.64, -27.54),
    ("203_moza",        -63.32, -25.82),
    ("ith_plant",       -22.44, -23.75),
]


def _point_to_obb_dist_2d(
    px: float,
    py: float,
    cx: float,
    cy: float,
    hx: float,
    hy: float,
    yaw_deg: float,
) -> float:
    dx, dy = px - cx, py - cy
    rad = math.radians(-yaw_deg)
    c, s = math.cos(rad), math.sin(rad)
    lx = dx * c - dy * s
    ly = dx * s + dy * c
    ox = max(0.0, abs(lx) - hx)
    oy = max(0.0, abs(ly) - hy)
    return math.hypot(ox, oy)


def build_all_models(pack_dir: Path, only_stems: set[str] | None = None) -> None:
    import bmesh
    import bpy
    from mathutils import Euler, Matrix, Vector

    from build_env_pbr_lib import (
        _merge_sub,
        add_beveled_box,
        add_curved_foliage_card,
        add_cylinder,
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
    )

    class DxunFloraMaterialCache:
        """
        1024px alpha-cutout (`MASK` + `doubleSided`) Dxun/Onderon botanical leaflet atlases
        AND 512px clean freshly-constructed 3951 BBY Telos Citadel Station Ithorian hardware PBR materials.
        """

        def __init__(self, tmp_dir: Path):
            self.tmp_dir = tmp_dir
            self._specs: dict[str, dict] = {}
            self._mats: dict[str, bpy.types.Material] = {}
            self._build_specs()

        def reset_for_scene(self) -> None:
            self._mats.clear()

        def get(self, key: str) -> bpy.types.Material:
            if key not in self._mats:
                self._mats[key] = make_pbr_mat(f"pr_dxun_{key}", self.tmp_dir, **self._specs[key])
            return self._mats[key]

        def _make_pinnate_fern_card(self, seed: int) -> dict:
            """1024x1024 RGBA pinnate Dxun jungle fern card with 30 distinct serrated pinnae (individual leaflets!)."""
            S = 1024
            rng = random.Random(seed)
            rgb = np.zeros((S, S, 3), dtype=np.float32)
            alpha = np.zeros((S, S), dtype=np.uint8)
            hbuf = np.zeros((S, S), dtype=np.float32)
            ao_buf = np.full((S, S), 0.85, dtype=np.float32)
            rough_buf = np.full((S, S), 0.78, dtype=np.float32)

            # Graceful curved central rachis from bottom-center (512, 1018) to tip (512+sway, 42)
            x0, y0 = 512.0, 1018.0
            flen = 972.0
            ang = 0.03
            bend = -0.055
            _paint_card_leaflet(
                rgb, alpha, hbuf, ao_buf, rough_buf,
                x0, y0, flen, ang, bend, half_w_max=10.5,
                col_base=(0.06, 0.14, 0.05), col_tip=(0.14, 0.25, 0.09), col_vein=(0.24, 0.35, 0.14),
                z_layer=0.28, shape_power=0.45, serration=0.0, rough_base=0.84,
            )

            dx = math.sin(ang) * flen
            dy = -math.cos(ang) * flen
            px, py = -dy * bend, dx * bend

            n_pairs = 15  # 30 individual lateral pinnae + 1 terminal pinna = 31 distinct leaflets!
            for i in range(n_pairs):
                t = 0.08 + (i / (n_pairs - 1)) * 0.85
                sx = x0 + dx * t + px * (t * t)
                sy = y0 + dy * t + py * (t * t)
                tx = dx + 2.0 * px * t
                ty = dy + 2.0 * py * t
                tang = math.atan2(tx, -ty)

                # Classic sword-fern silhouette: fullest around t=0.28..0.44, gracefully tapering to tip
                env = math.sin((t ** 0.68) * math.pi) * (1.02 - 0.18 * t)
                plen = max(68.0, 395.0 * env)
                phw = max(13.0, 29.0 * (0.45 + 0.55 * env))

                for side in (-1.0, 1.0):
                    # Subtle alternating offset along rachis for authentic botanical rhythm
                    off_t = 0.010 * (1.0 if side > 0 else -1.0)
                    px0 = sx + tx * off_t
                    py0 = sy + ty * off_t
                    pang = tang + side * (1.08 - 0.34 * t) + rng.uniform(-0.04, 0.04)
                    # Chlorophyll variation leaf-to-leaf
                    jit = 1.0 + rng.uniform(-0.10, 0.10)
                    cb = (0.055 * jit, 0.165 * jit, 0.055 * jit)
                    ct = ((0.14 + 0.08 * t) * jit, (0.29 + 0.09 * t) * jit, (0.095 + 0.03 * t) * jit)
                    cv = (0.28, 0.42, 0.17)
                    _paint_card_leaflet(
                        rgb, alpha, hbuf, ao_buf, rough_buf,
                        px0, py0, plen * rng.uniform(0.94, 1.05), pang, bend=side * 0.15,
                        half_w_max=phw,
                        col_base=cb, col_tip=ct, col_vein=cv,
                        z_layer=0.38 + i * 0.025 + (0.008 if side > 0 else 0.0),
                        shape_power=0.66, serration=0.14, serr_freq=8.5, rough_base=0.77,
                        tip_weath=(0.28, 0.33, 0.12),
                    )
            # Terminal apical pinna
            tip_x = x0 + dx * 0.94 + px * (0.94 ** 2)
            tip_y = y0 + dy * 0.94 + py * (0.94 ** 2)
            _paint_card_leaflet(
                rgb, alpha, hbuf, ao_buf, rough_buf,
                tip_x, tip_y, 76.0, ang, bend=0.05, half_w_max=16.0,
                col_base=(0.12, 0.26, 0.09), col_tip=(0.22, 0.38, 0.13), col_vein=(0.34, 0.48, 0.20),
                z_layer=0.82, shape_power=0.70, serration=0.08, rough_base=0.75,
            )
            return _finalize_mask_card(rgb, alpha, hbuf, ao_buf, rough_buf, seed + 17, rough_default=0.78)

        def _make_rainforest_palm_card(self, seed: int) -> dict:
            """1024x1024 RGBA Onderonian split tropical rainforest palm / broadleaf frond (18 bold split leaflets!)."""
            S = 1024
            rng = random.Random(seed)
            rgb = np.zeros((S, S, 3), dtype=np.float32)
            alpha = np.zeros((S, S), dtype=np.uint8)
            hbuf = np.zeros((S, S), dtype=np.float32)
            ao_buf = np.full((S, S), 0.85, dtype=np.float32)
            rough_buf = np.full((S, S), 0.72, dtype=np.float32)

            x0, y0 = 512.0, 1018.0
            flen = 930.0
            ang = -0.02
            bend = 0.04
            # Slender sturdy tropical petiole + rachis
            _paint_card_leaflet(
                rgb, alpha, hbuf, ao_buf, rough_buf,
                x0, y0, flen * 0.92, ang, bend, half_w_max=13.5,
                col_base=(0.07, 0.15, 0.06), col_tip=(0.18, 0.29, 0.10), col_vein=(0.32, 0.44, 0.17),
                z_layer=0.30, shape_power=0.40, serration=0.0, rough_base=0.76,
            )
            dx, dy = math.sin(ang) * flen, -math.cos(ang) * flen
            px, py = -dy * bend, dx * bend

            n_pairs = 9  # 18 sweeping split tropical rainforest leaflets + forked crown!
            for i in range(n_pairs):
                t = 0.16 + (i / (n_pairs - 1)) * 0.74
                sx = x0 + dx * t + px * (t * t)
                sy = y0 + dy * t + py * (t * t)
                tx = dx + 2.0 * px * t
                ty = dy + 2.0 * py * t
                tang = math.atan2(tx, -ty)

                env = math.sin(((t - 0.06) ** 0.72) * math.pi * 0.95)
                slen = max(135.0, 415.0 * (0.45 + 0.55 * env))
                shw = max(24.0, 48.0 * (0.55 + 0.45 * env))

                for side in (-1.0, 1.0):
                    pang = tang + side * (0.98 - 0.46 * t) + rng.uniform(-0.04, 0.04)
                    jit = 1.0 + rng.uniform(-0.09, 0.09)
                    cb = (0.06 * jit, 0.17 * jit, 0.06 * jit)
                    ct = ((0.20 + 0.07 * t) * jit, (0.34 + 0.06 * t) * jit, (0.11 + 0.02 * t) * jit)
                    cv = (0.36, 0.48, 0.20)
                    _paint_card_leaflet(
                        rgb, alpha, hbuf, ao_buf, rough_buf,
                        sx, sy, slen * rng.uniform(0.94, 1.05), pang, bend=side * 0.18,
                        half_w_max=shw,
                        col_base=cb, col_tip=ct, col_vein=cv,
                        z_layer=0.38 + i * 0.04 + (0.012 if side > 0 else 0.0),
                        shape_power=0.72, serration=0.04, serr_freq=5.0, rough_base=0.72,
                        tip_weath=(0.30, 0.36, 0.13),
                    )
            # Forked apical twin crown blades
            tip_x = x0 + dx * 0.90 + px * (0.90 ** 2)
            tip_y = y0 + dy * 0.90 + py * (0.90 ** 2)
            for side in (-1.0, 1.0):
                _paint_card_leaflet(
                    rgb, alpha, hbuf, ao_buf, rough_buf,
                    tip_x, tip_y, 130.0, ang + side * 0.22, bend=side * 0.08, half_w_max=28.0,
                    col_base=(0.15, 0.28, 0.09), col_tip=(0.27, 0.40, 0.14), col_vein=(0.40, 0.50, 0.22),
                    z_layer=0.84, shape_power=0.72, serration=0.03, rough_base=0.71,
                )
            return _finalize_mask_card(rgb, alpha, hbuf, ao_buf, rough_buf, seed + 23, rough_default=0.72)

        def _make_vine_sprig_card(self, seed: int) -> dict:
            """1024x1024 RGBA trailing Dxun rainforest vine sprig with 20 alternating serrated heart-pointed leaflets."""
            S = 1024
            rng = random.Random(seed)
            rgb = np.zeros((S, S, 3), dtype=np.float32)
            alpha = np.zeros((S, S), dtype=np.uint8)
            hbuf = np.zeros((S, S), dtype=np.float32)
            ao_buf = np.full((S, S), 0.85, dtype=np.float32)
            rough_buf = np.full((S, S), 0.74, dtype=np.float32)

            # Sinuous central vine runner from bottom-center (512, 1018) to top (512, 46)
            n_st = 22
            ts = np.linspace(0.0, 1.0, n_st, dtype=np.float32)
            vx = 512.0 + np.sin(ts * math.tau * 1.45) * 68.0
            vy = 1016.0 - ts * 955.0
            for k in range(n_st - 1):
                sx, sy = float(vx[k]), float(vy[k])
                ex, ey = float(vx[k + 1]), float(vy[k + 1])
                seg_l = math.hypot(ex - sx, ey - sy)
                seg_a = math.atan2(ex - sx, -(ey - sy))
                _paint_card_leaflet(
                    rgb, alpha, hbuf, ao_buf, rough_buf,
                    sx, sy, seg_l + 6.0, seg_a, bend=0.0, half_w_max=7.0 - 3.5 * float(ts[k]),
                    col_base=(0.14, 0.20, 0.08), col_tip=(0.16, 0.24, 0.10), col_vein=(0.24, 0.32, 0.14),
                    z_layer=0.28, shape_power=0.35, serration=0.0, rough_base=0.84,
                )

            # 20 alternating vine leaflets branching out left & right on short petioles
            for idx in range(20):
                t = 0.06 + (idx / 19.0) * 0.88
                px0 = 512.0 + math.sin(t * math.tau * 1.45) * 68.0
                py0 = 1016.0 - t * 955.0
                side = 1.0 if idx % 2 == 0 else -1.0
                l_ang = side * rng.uniform(0.72, 1.25) + rng.uniform(-0.14, 0.14)
                # Taper leaf size gently toward trailing tip
                scale_t = 1.08 - 0.44 * t
                l_len = rng.uniform(145.0, 205.0) * scale_t
                l_hw = rng.uniform(42.0, 58.0) * scale_t
                # Short petiole stem
                _paint_card_leaflet(
                    rgb, alpha, hbuf, ao_buf, rough_buf,
                    px0, py0, 34.0 * scale_t, l_ang, bend=0.0, half_w_max=3.5,
                    col_base=(0.14, 0.22, 0.09), col_tip=(0.18, 0.28, 0.11), col_vein=(0.24, 0.34, 0.14),
                    z_layer=0.32, shape_power=0.4, serration=0.0, rough_base=0.82,
                )
                bx = px0 + math.sin(l_ang) * (24.0 * scale_t)
                by = py0 - math.cos(l_ang) * (24.0 * scale_t)
                jit = 1.0 + rng.uniform(-0.12, 0.12)
                _paint_card_leaflet(
                    rgb, alpha, hbuf, ao_buf, rough_buf,
                    bx, by, l_len, l_ang, bend=side * rng.uniform(0.08, 0.18),
                    half_w_max=l_hw,
                    col_base=(0.065 * jit, 0.185 * jit, 0.065 * jit),
                    col_tip=(0.19 * jit, 0.35 * jit, 0.12 * jit),
                    col_vein=(0.34, 0.48, 0.20),
                    z_layer=0.38 + idx * 0.025,
                    shape_power=0.84, serration=0.10, serr_freq=7.0, rough_base=0.73,
                    tip_weath=(0.28, 0.34, 0.13),
                )
            return _finalize_mask_card(rgb, alpha, hbuf, ao_buf, rough_buf, seed + 31, rough_default=0.74)

        def _make_grass_sedge_card(self, seed: int) -> dict:
            """1024x1024 RGBA airy Dxun grass & sedge understory tuft (20 slender curved blades + 4 tiny fern shoots)."""
            S = 1024
            rng = random.Random(seed)
            rgb = np.zeros((S, S, 3), dtype=np.float32)
            alpha = np.zeros((S, S), dtype=np.uint8)
            hbuf = np.zeros((S, S), dtype=np.float32)
            ao_buf = np.full((S, S), 0.85, dtype=np.float32)
            rough_buf = np.full((S, S), 0.78, dtype=np.float32)

            # 20 slender gracefully arching sedge & grass blades fanning from bottom base
            for i in range(20):
                frac = (i + 0.5) / 20.0
                bx = 165.0 + frac * 694.0 + rng.uniform(-16.0, 16.0)
                rel = (bx - 512.0) / 360.0
                env = 0.70 + 0.34 * max(0.0, 1.0 - rel * rel)
                blen = rng.uniform(440.0, 910.0) * env
                ang = rel * 0.48 + rng.uniform(-0.18, 0.18)
                jit = 1.0 + rng.uniform(-0.12, 0.12)
                _paint_card_leaflet(
                    rgb, alpha, hbuf, ao_buf, rough_buf,
                    bx, 1018.0, blen, ang, bend=ang * 0.45 + rng.uniform(-0.12, 0.12),
                    half_w_max=rng.uniform(14.0, 22.0),
                    col_base=(0.05 * jit, 0.15 * jit, 0.05 * jit),
                    col_tip=(0.18 * jit, 0.33 * jit, 0.10 * jit),
                    col_vein=(0.30, 0.44, 0.17),
                    z_layer=0.24 + (i % 5) * 0.08,
                    shape_power=0.58, serration=0.0, rough_base=0.79,
                    tip_weath=(0.30, 0.34, 0.12),
                )

            # 4 tiny delicate baby pinnate Dxun fern shoots nestled in the understory base
            for fi, (fx, flen, fang) in enumerate([
                (295.0, 440.0, -0.34),
                (445.0, 520.0, -0.10),
                (590.0, 505.0, +0.14),
                (735.0, 420.0, +0.36),
            ]):
                fbend = fang * 0.35
                dx, dy = math.sin(fang) * flen, -math.cos(fang) * flen
                px, py = -dy * fbend, dx * fbend
                _paint_card_leaflet(
                    rgb, alpha, hbuf, ao_buf, rough_buf,
                    fx, 1018.0, flen, fang, fbend, half_w_max=5.5,
                    col_base=(0.07, 0.16, 0.06), col_tip=(0.16, 0.28, 0.10), col_vein=(0.26, 0.38, 0.15),
                    z_layer=0.66, shape_power=0.45, serration=0.0, rough_base=0.80,
                )
                for pi in range(7):
                    t = 0.20 + (pi / 6.0) * 0.72
                    sx = fx + dx * t + px * (t * t)
                    sy = 1018.0 + dy * t + py * (t * t)
                    tang = math.atan2(dx + 2.0 * px * t, -(dy + 2.0 * py * t))
                    penv = math.sin(t * math.pi)
                    for side in (-1.0, 1.0):
                        _paint_card_leaflet(
                            rgb, alpha, hbuf, ao_buf, rough_buf,
                            sx, sy, max(36.0, 118.0 * penv), tang + side * (1.0 - 0.28 * t),
                            bend=side * 0.14, half_w_max=max(9.0, 16.0 * penv),
                            col_base=(0.07, 0.19, 0.06), col_tip=(0.21, 0.37, 0.12), col_vein=(0.34, 0.48, 0.20),
                            z_layer=0.70 + pi * 0.02, shape_power=0.68, serration=0.10, rough_base=0.76,
                        )
            return _finalize_mask_card(rgb, alpha, hbuf, ao_buf, rough_buf, seed + 41, rough_default=0.78)

        def _make_bromeliad_card(self, seed: int) -> dict:
            """1024x1024 RGBA Onderon Iziz crimson-amber bromeliad & orchid floral bract spray (bloom-safe!)."""
            S = 1024
            rng = random.Random(seed)
            rgb = np.zeros((S, S, 3), dtype=np.float32)
            alpha = np.zeros((S, S), dtype=np.uint8)
            hbuf = np.zeros((S, S), dtype=np.float32)
            ao_buf = np.full((S, S), 0.85, dtype=np.float32)
            rough_buf = np.full((S, S), 0.72, dtype=np.float32)

            # 6 recurved dark-emerald basal rosette sword leaves cradling the stalk
            for bx, blen, bang, bhw in [
                (485.0, 490.0, -0.78, 42.0),
                (540.0, 495.0, +0.76, 42.0),
                (495.0, 560.0, -0.46, 46.0),
                (530.0, 555.0, +0.44, 46.0),
                (505.0, 420.0, -1.04, 36.0),
                (520.0, 425.0, +1.02, 36.0),
            ]:
                _paint_card_leaflet(
                    rgb, alpha, hbuf, ao_buf, rough_buf,
                    bx, 1016.0, blen, bang, bend=math.copysign(0.24, bang), half_w_max=bhw,
                    col_base=(0.05, 0.14, 0.05), col_tip=(0.14, 0.28, 0.09), col_vein=(0.26, 0.39, 0.15),
                    z_layer=0.25, shape_power=0.68, serration=0.04, rough_base=0.76,
                )

            # Central floral scape stalk
            _paint_card_leaflet(
                rgb, alpha, hbuf, ao_buf, rough_buf,
                512.0, 1016.0, 820.0, 0.0, 0.02, half_w_max=16.0,
                col_base=(0.08, 0.16, 0.06), col_tip=(0.30, 0.12, 0.08), col_vein=(0.44, 0.22, 0.10),
                z_layer=0.38, shape_power=0.45, serration=0.0, rough_base=0.78,
            )

            # 12 layered tapered Onderon crimson-to-warm-amber floral bracts rising up the inflorescence!
            for k in range(6):
                ty = 650.0 - k * 96.0
                blen = 275.0 - k * 24.0
                bhw = 48.0 - k * 4.2
                for side in (-1.0, 1.0):
                    bang = side * (0.64 - k * 0.065) + rng.uniform(-0.04, 0.04)
                    _paint_card_leaflet(
                        rgb, alpha, hbuf, ao_buf, rough_buf,
                        512.0 + side * 8.0, ty, blen, bang, bend=side * 0.16, half_w_max=bhw,
                        col_base=(0.34, 0.08, 0.08),
                        col_tip=(0.60, 0.35, 0.13),
                        col_vein=(0.65, 0.46, 0.18),
                        z_layer=0.46 + k * 0.06 + (0.015 if side > 0 else 0.0),
                        shape_power=0.72, serration=0.03, rough_base=0.71,
                    )
            # Crown terminal golden-crimson spear bract
            _paint_card_leaflet(
                rgb, alpha, hbuf, ao_buf, rough_buf,
                512.0, 195.0, 155.0, 0.0, 0.03, half_w_max=34.0,
                col_base=(0.42, 0.12, 0.09), col_tip=(0.64, 0.44, 0.16), col_vein=(0.67, 0.54, 0.22),
                z_layer=0.86, shape_power=0.72, serration=0.02, rough_base=0.70,
            )
            return _finalize_mask_card(rgb, alpha, hbuf, ao_buf, rough_buf, seed + 53, rough_default=0.72)

        def _make_soil_moss(self, seed: int) -> dict:
            """512x512 rich damp dark volcanic Dxun humus & velvety emerald bryophyte moss carpet."""
            S = 512
            n_macro = fbm(S, S, seed, 5)
            n_mid = fbm(S, S, seed + 23, 5)
            rng = np.random.default_rng(seed + 59)
            n_micro = rng.random((S, S)).astype(np.float32)
            moss_m = np.clip((n_macro * 0.55 + n_mid * 0.45 - 0.34) * 3.2, 0.0, 1.0)
            h = np.clip(0.30 + 0.24 * n_mid + 0.18 * moss_m + 0.14 * n_micro, 0.05, 0.96)
            alb = np.zeros((S, S, 3), dtype=np.float32)
            soil_rgb = (0.10, 0.08, 0.055)
            moss_deep = (0.055, 0.17, 0.065)
            moss_bright = (0.115, 0.27, 0.095)
            for c in range(3):
                mcol = moss_deep[c] * (1.0 - n_micro * 0.55) + moss_bright[c] * (n_micro * 0.55)
                col = (soil_rgb[c] * (1.0 - moss_m) + mcol * moss_m) * (0.78 + 0.36 * n_mid)
                alb[:, :, c] = np.clip(col, 0.02, 0.42)
            orm = np.zeros((S, S, 3), dtype=np.float32)
            orm[:, :, 0] = np.clip(0.62 + 0.32 * n_mid, 0.34, 1.0)
            orm[:, :, 1] = np.clip(0.86 + 0.08 * (1.0 - n_micro), 0.78, 0.96)
            orm[:, :, 2] = 0.0
            return dict(
                albedo=np.clip(alb * 255.0, 0, 255).astype(np.uint8),
                normal=height_to_normal(h, strength=4.2),
                orm=np.clip(orm * 255.0, 0, 255).astype(np.uint8),
            )

        def _make_sapling_bark(self, seed: int) -> dict:
            """256x256 warm furrowed & ringed Onderonian palm-sapling / Bafforr young bark."""
            S = 256
            yy, xx = np.mgrid[0:S, 0:S].astype(np.float32) / S
            n1 = fbm(S, S, seed, 4)
            rings = 0.5 + 0.5 * np.sin(yy * math.tau * 16.0 + n1 * 2.5)
            fibers = brushed_noise(S, S, seed + 13, horiz=False)
            h = np.clip(0.50 + 0.20 * rings + 0.14 * fibers, 0.05, 0.96)
            alb = np.zeros((S, S, 3), dtype=np.float32)
            base = (0.30, 0.22, 0.15)
            ring_c = (0.20, 0.15, 0.10)
            for c in range(3):
                col = (ring_c[c] * (1.0 - rings) + base[c] * rings) * (0.84 + 0.28 * fibers)
                alb[:, :, c] = np.clip(col, 0.04, 0.52)
            orm = np.zeros((S, S, 3), dtype=np.float32)
            orm[:, :, 0] = np.clip(0.70 + 0.26 * rings, 0.45, 1.0)
            orm[:, :, 1] = np.clip(0.84 + 0.10 * (1.0 - rings), 0.74, 0.95)
            orm[:, :, 2] = 0.0
            return dict(
                albedo=np.clip(alb * 255.0, 0, 255).astype(np.uint8),
                normal=height_to_normal(h, strength=3.4),
                orm=np.clip(orm * 255.0, 0, 255).astype(np.uint8),
            )

        def _make_ith_travertine(self, seed: int) -> dict:
            """
            512x512 Clean, freshly constructed 3951 BBY Citadel Station honed Republic travertine-limestone!
            Brand-new post-war station finish: crisp honed mineral grain, subtle horizontal sedimentary
            veining, architectural panel seam bevels, and subtle organic moisture darkening ONLY along
            the very top soil-contact lip (ZERO cracks, ZERO grime, ZERO rust!).
            """
            S = 512
            yy, xx = np.mgrid[0:S, 0:S].astype(np.float32) / S
            n_grain = fbm(S, S, seed, 5)
            n_vein = brushed_noise(S, S, seed + 11, horiz=True)
            n_fine = fbm(S, S, seed + 29, 4)

            # Subtle clean architectural panel joint lines + subtle horizontal sedimentary travertine veining
            seam_x = (np.abs((xx * 2.0) % 1.0 - 0.5) > 0.492).astype(np.float32)
            seam_y = ((np.abs(yy - 0.14) < 0.006) | (np.abs(yy - 0.86) < 0.006)).astype(np.float32)
            seams = np.maximum(seam_x, seam_y)

            # Gentle organic damp-soil/mist hydration darkening ONLY near the very top planter lip (yy < 0.12)
            damp_lip = np.clip((0.12 - yy) / 0.12, 0.0, 1.0) * (0.55 + 0.45 * n_grain) * 0.48
            vein_band = 0.5 + 0.5 * np.sin(yy * math.tau * 7.0 + n_vein * 3.8)

            h = np.clip(0.56 + 0.06 * n_vein + 0.05 * n_grain + 0.03 * vein_band - 0.32 * seams, 0.05, 0.96)

            # Grounded warm Republic honed limestone-travertine (clean, refined, bloom-safe <= 0.58!)
            stone_light = (0.49, 0.47, 0.43)
            stone_vein = (0.41, 0.39, 0.35)
            alb = np.zeros((S, S, 3), dtype=np.float32)
            for c in range(3):
                col = stone_vein[c] * (1.0 - vein_band * 0.65) + stone_light[c] * (vein_band * 0.65)
                col *= (0.91 + 0.14 * n_grain + 0.06 * (n_fine - 0.5))
                col *= (1.0 - 0.24 * damp_lip)
                col *= (1.0 - 0.36 * seams)
                alb[:, :, c] = np.clip(col, 0.06, 0.58)

            orm = np.zeros((S, S, 3), dtype=np.float32)
            orm[:, :, 0] = np.clip(0.96 - 0.42 * seams - 0.08 * damp_lip, 0.45, 1.0)
            # Clean honed architectural stone (0.62-0.76), slightly satin where misted near planter rim (0.42-0.52)
            orm[:, :, 1] = np.clip(0.66 + 0.10 * (1.0 - n_vein) - 0.22 * damp_lip + 0.10 * seams, 0.38, 0.84)
            orm[:, :, 2] = 0.0  # Honed architectural stone — non-metallic!
            return dict(
                albedo=np.clip(alb * 255.0, 0, 255).astype(np.uint8),
                normal=height_to_normal(h, strength=2.2),
                orm=np.clip(orm * 255.0, 0, 255).astype(np.uint8),
            )

        def _make_ith_bronze(self, seed: int) -> dict:
            """512x512 Clean freshly brushed satin anodized Republic-bronze trim, clamping rails & brackets."""
            S = 512
            yy, xx = np.mgrid[0:S, 0:S].astype(np.float32) / S
            br = brushed_noise(S, S, seed, horiz=True)
            n = fbm(S, S, seed + 19, 4)
            # Precision architectural edge chamfers & subtle recessed fastener dimples
            lx, ly = (xx * 4.0) % 1.0, (yy * 4.0) % 1.0
            rivet = np.clip(1.0 - np.sqrt((lx - 0.5) ** 2 + (ly - 0.5) ** 2) / 0.075, 0.0, 1.0) * ((np.abs(yy - 0.5) < 0.35).astype(np.float32))
            h = np.clip(0.52 + 0.12 * br + 0.05 * n + 0.18 * rivet, 0.05, 0.98)

            # Warm freshly anodized Republic champagne-bronze (satin sheen, bloom-safe!)
            alb = np.zeros((S, S, 3), dtype=np.float32)
            alb[:, :, 0] = np.clip(0.45 + 0.10 * br + 0.04 * rivet - 0.04 * (1.0 - n), 0.10, 0.62)
            alb[:, :, 1] = np.clip(0.36 + 0.08 * br + 0.03 * rivet - 0.03 * (1.0 - n), 0.08, 0.52)
            alb[:, :, 2] = np.clip(0.24 + 0.06 * br + 0.02 * rivet - 0.02 * (1.0 - n), 0.06, 0.38)

            orm = np.zeros((S, S, 3), dtype=np.float32)
            orm[:, :, 0] = np.clip(0.92 + 0.08 * n, 0.68, 1.0)
            orm[:, :, 1] = np.clip(0.28 + 0.12 * (1.0 - br), 0.22, 0.44)
            orm[:, :, 2] = np.full((S, S), 0.85, dtype=np.float32)
            return dict(
                albedo=np.clip(alb * 255.0, 0, 255).astype(np.uint8),
                normal=height_to_normal(h, strength=2.0),
                orm=np.clip(orm * 255.0, 0, 255).astype(np.uint8),
            )

        def _make_ith_plinth(self, seed: int) -> dict:
            """256x256 Clean matte dark anodized architectural charcoal-bronze toe-kick plinth & recessed housing."""
            S = 256
            yy, xx = np.mgrid[0:S, 0:S].astype(np.float32) / S
            br = brushed_noise(S, S, seed, horiz=True)
            n = fbm(S, S, seed + 7, 4)
            seam = ((np.abs((xx * 2.0) % 1.0 - 0.5) > 0.475) | (np.abs(yy - 0.20) < 0.018) | (np.abs(yy - 0.80) < 0.018)).astype(np.float32)
            flute = (0.5 + 0.5 * np.sin(yy * math.tau * 8.0)) * 0.14
            h = np.clip(0.54 + 0.14 * br + 0.12 * n + flute - 0.36 * seam, 0.05, 0.96)
            alb = np.zeros((S, S, 3), dtype=np.float32)
            alb[:, :, 0] = np.clip(0.14 + 0.04 * br - 0.04 * seam, 0.05, 0.24)
            alb[:, :, 1] = np.clip(0.15 + 0.04 * br - 0.04 * seam, 0.05, 0.25)
            alb[:, :, 2] = np.clip(0.165 + 0.04 * br - 0.04 * seam, 0.06, 0.27)
            orm = np.zeros((S, S, 3), dtype=np.float32)
            orm[:, :, 0] = np.clip(0.90 - 0.32 * seam + 0.08 * n, 0.48, 1.0)
            orm[:, :, 1] = np.clip(0.42 + 0.14 * (1.0 - br) + 0.12 * seam, 0.32, 0.68)
            orm[:, :, 2] = np.clip(0.74 - 0.20 * seam, 0.45, 0.84)
            return dict(
                albedo=np.clip(alb * 255.0, 0, 255).astype(np.uint8),
                normal=height_to_normal(h, strength=3.4),
                orm=np.clip(orm * 255.0, 0, 255).astype(np.uint8),
            )

        def _make_ith_pipe(self, seed: int) -> dict:
            """256x256 Clean freshly brushed satin copper-titanium irrigation lines, manifold collars & power conduits."""
            S = 256
            yy, xx = np.mgrid[0:S, 0:S].astype(np.float32) / S
            br = brushed_noise(S, S, seed, horiz=False)
            n = fbm(S, S, seed + 17, 4)
            collar = (np.abs((yy * 4.0) % 1.0 - 0.5) > 0.43).astype(np.float32)
            rib = (0.5 + 0.5 * np.sin(xx * math.tau * 6.0)) * 0.12
            h = np.clip(0.50 + 0.14 * br + 0.10 * n + rib + 0.28 * collar, 0.05, 0.96)
            alb = np.zeros((S, S, 3), dtype=np.float32)
            alb[:, :, 0] = np.clip(0.56 + 0.08 * br - 0.06 * collar, 0.25, 0.66)
            alb[:, :, 1] = np.clip(0.45 + 0.07 * br - 0.05 * collar, 0.20, 0.56)
            alb[:, :, 2] = np.clip(0.36 + 0.06 * br - 0.04 * collar, 0.16, 0.46)
            orm = np.zeros((S, S, 3), dtype=np.float32)
            orm[:, :, 0] = np.clip(0.92 - 0.18 * collar + 0.06 * n, 0.64, 1.0)
            orm[:, :, 1] = np.clip(0.24 + 0.12 * (1.0 - br) + 0.10 * collar, 0.18, 0.46)
            orm[:, :, 2] = np.clip(0.88 - 0.10 * collar, 0.72, 0.94)
            return dict(
                albedo=np.clip(alb * 255.0, 0, 255).astype(np.uint8),
                normal=height_to_normal(h, strength=3.4),
                orm=np.clip(orm * 255.0, 0, 255).astype(np.uint8),
            )

        def _make_grow_louver(self) -> dict:
            """256x256 Precision architectural bronze louvers over warm-daylight botanical grow-lamp diffuser."""
            S = 256
            yy, xx = np.mgrid[0:S, 0:S].astype(np.float32) / S
            n_lv = fbm(S, S, 863, 4)
            louver = (np.sin(xx * math.tau * 12.0) > 0.34) | (yy < 0.18) | (yy > 0.82)
            lv_f = louver.astype(np.float32)
            h_lv = np.clip(0.32 + 0.46 * lv_f + 0.12 * n_lv, 0.05, 0.96)
            alb = np.zeros((S, S, 3), dtype=np.float32)
            em = np.zeros((S, S, 3), dtype=np.float32)
            alb[:, :, 0] = np.where(louver, 0.24, 0.66)
            alb[:, :, 1] = np.where(louver, 0.20, 0.72)
            alb[:, :, 2] = np.where(louver, 0.16, 0.58)
            em[:, :, 0] = np.where(louver, 0.0, 0.64)
            em[:, :, 1] = np.where(louver, 0.0, 0.72)
            em[:, :, 2] = np.where(louver, 0.0, 0.54)
            orm = np.zeros((S, S, 3), dtype=np.float32)
            orm[:, :, 0] = np.clip(0.92 - 0.18 * (1.0 - lv_f), 0.64, 1.0)
            orm[:, :, 1] = np.clip(np.where(louver, 0.34 + 0.10 * n_lv, 0.26 + 0.08 * n_lv), 0.18, 0.52)
            orm[:, :, 2] = np.where(louver, 0.82, 0.0)
            return dict(
                albedo=np.clip(alb * 255.0, 0, 255).astype(np.uint8),
                normal=height_to_normal(h_lv, strength=3.0),
                orm=np.clip(orm * 255.0, 0, 255).astype(np.uint8),
                emissive=np.clip(em * 255.0, 0, 255).astype(np.uint8),
                emissive_strength=0.72,
            )

        def _build_specs(self) -> None:
            # 5 crisp 1024x1024 alpha-cutout (`MASK`, `doubleSided=True`) botanical leaflet cards
            self._specs["fern"] = self._make_pinnate_fern_card(seed=801)
            self._specs["broadleaf"] = self._make_rainforest_palm_card(seed=811)
            self._specs["vine"] = self._make_vine_sprig_card(seed=817)
            self._specs["grass_sedge"] = self._make_grass_sedge_card(seed=823)
            self._specs["bromeliad"] = self._make_bromeliad_card(seed=829)
            # Clean fresh Citadel Station architectural hardware & organic substrate materials
            self._specs["soil_moss"] = self._make_soil_moss(seed=831)
            self._specs["sapling_bark"] = self._make_sapling_bark(seed=839)
            self._specs["ith_travertine"] = self._make_ith_travertine(seed=841)
            self._specs["ith_bronze"] = self._make_ith_bronze(seed=847)
            self._specs["ith_plinth"] = self._make_ith_plinth(seed=853)
            self._specs["ith_pipe"] = self._make_ith_pipe(seed=859)
            self._specs["grow_louver"] = self._make_grow_louver()

    # ------------------------------------------------------------------
    # Lean Curved Alpha-Cutout Botanical Cards & Multi-Part Citadel Hardware
    # ------------------------------------------------------------------

    def add_moss_hummock(bm: bmesh.types.BMesh, center: Vector, rx: float, ry: float, rz: float) -> None:
        """Ultra-lean 24-tri organic moss pillow grounding fern roots into soil."""
        sub = bmesh.new()
        bmesh.ops.create_icosphere(sub, subdivisions=1, radius=1.0)
        for v in sub.verts:
            if v.co.z < -0.25:
                v.co.z = -0.25
            v.co.x = center.x + v.co.x * rx
            v.co.y = center.y + v.co.y * ry
            v.co.z = center.z + v.co.z * rz
        auto_box_uv(sub, scale=1.5)
        bmesh.ops.recalc_face_normals(sub, faces=sub.faces)
        ensure_positive_uvs(sub)
        _merge_sub(bm, sub, recalc=False)

    def add_box(
        bm: bmesh.types.BMesh,
        center: Vector,
        size: Vector,
        yaw_rad: float = 0.0,
        uv_scale: float = 0.85,
    ) -> None:
        """Clean closed-manifold architectural box rotated by yaw_rad around Z."""
        sub = bmesh.new()
        bmesh.ops.create_cube(sub, size=1.0)
        mat = Matrix.Translation(center) @ Matrix.Rotation(yaw_rad, 4, "Z") @ Matrix.Diagonal((size.x, size.y, size.z, 1.0))
        bmesh.ops.transform(sub, matrix=mat, verts=sub.verts)
        auto_box_uv(sub, scale=uv_scale)
        bmesh.ops.recalc_face_normals(sub, faces=sub.faces)
        ensure_positive_uvs(sub)
        _merge_sub(bm, sub, recalc=False)

    def add_bevel_part(
        bm: bmesh.types.BMesh,
        center: Vector,
        size: tuple[float, float, float],
        bevel: float = 0.014,
        yaw_rad: float = 0.0,
        segs: int = 1,
        uv_scale: float = 0.85,
    ) -> None:
        add_beveled_box(
            bm,
            (center.x, center.y, center.z),
            size,
            bevel=bevel,
            segs=segs,
            rot_xyz=(0.0, 0.0, yaw_rad),
            uv_scale=uv_scale,
        )

    def add_grass_sedge_tuft(
        bm_grass: bmesh.types.BMesh,
        pos: Vector,
        scale: float,
        rng: random.Random,
        n_cards: int = 3,
    ) -> None:
        """
        Airy 3D star/fan tuft of curved alpha-cutout Dxun grass & baby fern shoot cards
        (8 tris per card -> 24 tris for ~60 individual slender curved grass blades!).
        """
        base_yaw = rng.uniform(0.0, math.tau)
        for i in range(n_cards):
            ang = base_yaw + (i / n_cards) * math.tau + rng.uniform(-0.22, 0.22)
            bdir = Vector((math.cos(ang) * 0.28, math.sin(ang) * 0.28, 0.96)).normalized()
            jitter = Vector((rng.uniform(-0.06, 0.06), rng.uniform(-0.06, 0.06), -0.02))
            add_curved_foliage_card(
                bm_grass,
                origin=pos + jitter,
                direction=bdir,
                up_hint=Vector((math.cos(ang), math.sin(ang), 0.12)),
                length=rng.uniform(0.42, 0.62) * scale,
                width=rng.uniform(0.40, 0.56) * scale,
                arch_up=0.14,
                droop_tip=0.22,
                camber=0.18,
                roll_deg=rng.uniform(-14.0, 14.0),
                segs_v=2,
                segs_u=2,
            )

    def add_dxun_fern_cluster(
        bm_fern: bmesh.types.BMesh,
        bm_grass: bmesh.types.BMesh,
        bm_moss: bmesh.types.BMesh,
        pos: Vector,
        yaw_deg: float,
        scale: float,
        rng: random.Random,
        n_fronds: int = 7,
        segs_v: int = 3,
        add_moss: bool = True,
        front_n: Vector | None = None,
    ) -> None:
        """Graceful arching Dxun pinnate jungle fern rosette (30 crisp individual pinnae per curved card!)."""
        root = pos + Vector((0.0, 0.0, -0.03))
        if add_moss:
            add_moss_hummock(bm_moss, pos + Vector((0.0, 0.0, 0.02)), 0.22 * scale, 0.20 * scale, 0.085 * scale)
        base_yaw = math.radians(yaw_deg)
        for i in range(n_fronds):
            ang = base_yaw + (i / n_fronds) * math.tau + rng.uniform(-0.20, 0.20)
            is_inner = (i % 3 == 0)
            elev = rng.uniform(0.48, 0.72) if is_inner else rng.uniform(0.18, 0.40)
            bdir = Vector((math.cos(ang), math.sin(ang), elev)).normalized()
            if front_n is not None and bdir.dot(front_n) < -0.10:
                bdir = (bdir - front_n * (bdir.dot(front_n) - 0.12)).normalized()
            fl = (0.56 if is_inner else 0.78) * scale * rng.uniform(0.88, 1.12)
            fw = (0.34 if is_inner else 0.46) * scale * rng.uniform(0.88, 1.12)
            add_curved_foliage_card(
                bm_fern,
                origin=root + Vector((math.cos(ang) * 0.04, math.sin(ang) * 0.04, 0.04)),
                direction=bdir,
                up_hint=Vector((0.0, 0.0, 1.0)),
                length=fl,
                width=fw,
                arch_up=0.34 if is_inner else 0.28,
                droop_tip=0.28 if is_inner else 0.48,
                camber=0.14,
                roll_deg=rng.uniform(-16.0, 16.0),
                segs_v=segs_v,
                segs_u=2 if segs_v >= 3 else 1,
            )
        # Tuck airy understory grass/sedge card around root base
        add_grass_sedge_tuft(bm_grass, pos + Vector((0.0, 0.0, 0.01)), scale * 0.82, rng, n_cards=1)

    def add_onderon_broadleaf_cluster(
        bm_broad: bmesh.types.BMesh,
        bm_grass: bmesh.types.BMesh,
        bm_moss: bmesh.types.BMesh,
        pos: Vector,
        yaw_deg: float,
        scale: float,
        rng: random.Random,
        n_leaves: int = 5,
        segs_v: int = 3,
        add_moss: bool = True,
        front_n: Vector | None = None,
    ) -> None:
        """Lush Onderonian split-palm tropical rainforest plant (18 crisp split leaflets per curved card!)."""
        root = pos + Vector((0.0, 0.0, -0.03))
        if add_moss:
            add_moss_hummock(bm_moss, pos + Vector((0.0, 0.0, 0.02)), 0.22 * scale, 0.20 * scale, 0.085 * scale)
        base_yaw = math.radians(yaw_deg)
        for i in range(n_leaves):
            ang = base_yaw + (i / n_leaves) * math.tau + rng.uniform(-0.24, 0.24)
            elev = rng.uniform(0.28, 0.62)
            bdir = Vector((math.cos(ang), math.sin(ang), elev)).normalized()
            if front_n is not None and bdir.dot(front_n) < -0.10:
                bdir = (bdir - front_n * (bdir.dot(front_n) - 0.12)).normalized()
            fl = rng.uniform(0.64, 0.86) * scale
            fw = rng.uniform(0.48, 0.64) * scale
            add_curved_foliage_card(
                bm_broad,
                origin=root + Vector((math.cos(ang) * 0.04, math.sin(ang) * 0.04, 0.05)),
                direction=bdir,
                up_hint=Vector((0.0, 0.0, 1.0)),
                length=fl,
                width=fw,
                arch_up=0.30,
                droop_tip=0.38,
                camber=0.16,
                roll_deg=rng.uniform(-18.0, 18.0),
                segs_v=segs_v,
                segs_u=2 if segs_v >= 3 else 1,
            )
        add_grass_sedge_tuft(bm_grass, pos + Vector((0.0, 0.0, 0.01)), scale * 0.86, rng, n_cards=2 if add_moss else 1)

    def add_onderon_bromeliad_cluster(
        bm_fern: bmesh.types.BMesh,
        bm_brom: bmesh.types.BMesh,
        bm_grass: bmesh.types.BMesh,
        bm_moss: bmesh.types.BMesh,
        pos: Vector,
        yaw_deg: float,
        scale: float,
        rng: random.Random,
        segs_v: int = 2,
        add_moss: bool = True,
        front_n: Vector | None = None,
    ) -> None:
        """Compact Onderon jungle bromeliad: curved pinnate fern base + crossed 3D crimson-amber bract spire."""
        root = pos + Vector((0.0, 0.0, -0.02))
        if add_moss:
            add_moss_hummock(bm_moss, pos + Vector((0.0, 0.0, 0.015)), 0.20 * scale, 0.20 * scale, 0.075 * scale)
        base_yaw = math.radians(yaw_deg)
        for i in range(4):
            ang = base_yaw + (i / 4.0) * math.tau + rng.uniform(-0.18, 0.18)
            bdir = Vector((math.cos(ang), math.sin(ang), rng.uniform(0.18, 0.34))).normalized()
            if front_n is not None and bdir.dot(front_n) < -0.10:
                bdir = (bdir - front_n * (bdir.dot(front_n) - 0.12)).normalized()
            add_curved_foliage_card(
                bm_fern,
                origin=root + Vector((0.0, 0.0, 0.04)),
                direction=bdir,
                up_hint=Vector((0.0, 0.0, 1.0)),
                length=0.58 * scale * rng.uniform(0.9, 1.1),
                width=0.34 * scale,
                arch_up=0.26,
                droop_tip=0.40,
                camber=0.14,
                segs_v=segs_v,
                segs_u=1,
            )
        # 2 orthogonal crossed curved bromeliad inflorescence cards for crisp 360-degree volume!
        for k in range(2):
            ang = base_yaw + k * (math.pi * 0.5) + rng.uniform(-0.12, 0.12)
            up_h = Vector((math.cos(ang), math.sin(ang), 0.10)).normalized()
            add_curved_foliage_card(
                bm_brom,
                origin=root + Vector((0.0, 0.0, 0.04)),
                direction=Vector((math.cos(ang) * 0.14, math.sin(ang) * 0.14, 0.99)).normalized(),
                up_hint=up_h,
                length=0.54 * scale,
                width=0.42 * scale,
                arch_up=0.10,
                droop_tip=0.12,
                camber=0.12,
                segs_v=2,
                segs_u=1,
            )
        if add_moss:
            add_grass_sedge_tuft(bm_grass, pos + Vector((0.0, 0.0, 0.01)), scale * 0.72, rng, n_cards=1)

    def add_curved_stem(bm: bmesh.types.BMesh, pts: list[Vector], radii: list[float], segs: int = 6) -> None:
        """Clean closed-manifold organic tapered curved ringed palm-sapling trunk."""
        sub = bmesh.new()
        rings = []
        for p, r in zip(pts, radii):
            ring = []
            for s in range(segs):
                a = (s / segs) * math.tau
                ring.append(sub.verts.new(p + Vector((math.cos(a) * r, math.sin(a) * r, 0.0))))
            rings.append(ring)
        for k in range(len(rings) - 1):
            for s in range(segs):
                ns = (s + 1) % segs
                sub.faces.new((rings[k][s], rings[k][ns], rings[k + 1][ns], rings[k + 1][s]))
        vb = sub.verts.new(pts[0])
        vt = sub.verts.new(pts[-1])
        for s in range(segs):
            ns = (s + 1) % segs
            sub.faces.new((rings[0][ns], rings[0][s], vb))
            sub.faces.new((rings[-1][s], rings[-1][ns], vt))
        auto_box_uv(sub, scale=1.8)
        bmesh.ops.recalc_face_normals(sub, faces=sub.faces)
        ensure_positive_uvs(sub)
        _merge_sub(bm, sub, recalc=False)

    def add_onderon_sapling(
        bm_bark: bmesh.types.BMesh,
        bm_fern: bmesh.types.BMesh,
        bm_broad: bmesh.types.BMesh,
        bm_grass: bmesh.types.BMesh,
        bm_brom: bmesh.types.BMesh,
        bm_soil: bmesh.types.BMesh,
        pos: Vector,
        height: float,
        rng: random.Random,
        front_n: Vector | None = None,
    ) -> None:
        """
        Sculptural miniature Onderonian rainforest palm-sapling (`H = 0.95-1.35m`) for indoor
        Ithorian terraforming test beds: curved ringed woody stem + crown of 6 sweeping
        alpha-cutout split tropical palm fronds + basal fern skirt (zero wall poke-through!).
        """
        lean_ang = rng.uniform(0.0, math.tau)
        ld = Vector((math.cos(lean_ang), math.sin(lean_ang), 0.0))
        if front_n is not None:
            # Lean gently away from any back wall into the open room!
            ld = (front_n * 0.85 + ld * 0.35).normalized()
        stem_pts = [
            pos + Vector((0.0, 0.0, -0.04)),
            pos + ld * 0.05 + Vector((0.0, 0.0, height * 0.34)),
            pos + ld * 0.12 + Vector((0.0, 0.0, height * 0.66)),
            pos + ld * 0.16 + Vector((0.0, 0.0, height * 0.90)),
        ]
        add_curved_stem(bm_bark, stem_pts, [0.062, 0.046, 0.034, 0.022], segs=6)
        crown = stem_pts[-1]
        for i in range(6):
            ang = (i / 6.0) * math.tau + rng.uniform(-0.18, 0.18)
            elev = rng.uniform(0.30, 0.58) if i % 2 == 0 else rng.uniform(0.10, 0.28)
            bdir = Vector((math.cos(ang), math.sin(ang), elev)).normalized()
            if front_n is not None and bdir.dot(front_n) < 0.05:
                # Redirect back-pointing fronds gracefully forward/sideways so ZERO tips poke through living wall!
                bdir = (bdir - front_n * (bdir.dot(front_n) - 0.18)).normalized()
            tgt = bm_broad if i % 2 == 0 else bm_fern
            add_curved_foliage_card(
                tgt,
                origin=crown,
                direction=bdir,
                up_hint=Vector((0.0, 0.0, 1.0)),
                length=rng.uniform(0.64, 0.84),
                width=rng.uniform(0.46, 0.60),
                arch_up=0.32,
                droop_tip=0.46,
                camber=0.16,
                roll_deg=rng.uniform(-14.0, 14.0),
                segs_v=2,
                segs_u=2,
            )
        add_dxun_fern_cluster(
            bm_fern, bm_grass, bm_soil, pos, rng.uniform(0, 360), 0.78, rng,
            n_fronds=4, segs_v=2, add_moss=False, front_n=front_n,
        )

    def add_ith_terraforming_planter_bed(
        hw: dict[str, bmesh.types.BMesh],
        fol: dict[str, bmesh.types.BMesh],
        center: Vector,
        length: float,
        depth: float,
        height: float,
        yaw_deg: float,
        rng: random.Random,
        n_clusters: int = 5,
        add_saplings: int = 0,
        front_sign: float = 1.0,
        colliders_out: list[list[float]] | None = None,
        collider_z_max: float | None = None,
        has_back_wall: bool = False,
    ) -> None:
        """
        Compound multi-part freshly constructed 3951 BBY Citadel Station Ithorian Terraforming
        Planter Trough (15+ layered architectural sub-meshes!):
          - Dark anodized recessed toe-kick plinth
          - Satin anodized Republic-bronze base molding trim
          - Beveled honed travertine-limestone containment body + overhanging coping collar
          - 4-bar satin bronze perimeter clamping rim frame
          - Corner bronze L-bracket vertical clamping pilasters + mid-bay ribs & fastener caps
          - Recessed room-facing drainage trough + slatted bronze grate rails
          - External satin copper-titanium horizontal irrigation supply manifold pipe + feed risers + valve collars
          - Mounded volcanic Dxun humus & plush moss bed + curved alpha-cutout ferns, grass, palms, trailing vines & saplings!
        """
        bm_trav = hw["trav"]
        bm_bronze = hw["bronze"]
        bm_plinth = hw["plinth"]
        bm_pipe = hw["pipe"]
        bm_soil = hw["soil"]
        bm_bark = hw["bark"]

        bm_fern = fol["fern"]
        bm_broad = fol["broad"]
        bm_vine = fol["vine"]
        bm_grass = fol["grass"]
        bm_brom = fol["brom"]

        yaw_r = math.radians(yaw_deg)
        tang = Vector((math.cos(yaw_r), math.sin(yaw_r), 0.0))
        perp = Vector((-math.sin(yaw_r), math.cos(yaw_r), 0.0))
        front_n = perp * front_sign  # Room-facing normal!

        # 1. Dark anodized recessed floor toe-kick plinth (Z = 0.00..0.068m)
        add_box(bm_plinth, center + Vector((0.0, 0.0, 0.034)), Vector((length - 0.07, depth - 0.07, 0.068)), yaw_r)
        # 2. Satin anodized bronze base molding trim rail (Z = 0.064..0.094m)
        add_box(bm_bronze, center + Vector((0.0, 0.0, 0.079)), Vector((length + 0.015, depth + 0.015, 0.030)), yaw_r)
        # 3. Beveled stepped honed travertine-limestone main containment body (Z = 0.092..height-0.062m)
        body_h = max(0.14, height - 0.154)
        body_cz = 0.092 + body_h * 0.5
        add_bevel_part(bm_trav, center + Vector((0.0, 0.0, body_cz)), (length, depth, body_h), bevel=0.015, yaw_rad=yaw_r, segs=1)
        # 4. Upper overhanging honed travertine coping collar (Z = height-0.064..height-0.016m)
        add_box(bm_trav, center + Vector((0.0, 0.0, height - 0.040)), Vector((length + 0.055, depth + 0.055, 0.048)), yaw_r)
        # 5. Four-bar satin bronze perimeter clamping rim frame framing recessed soil cavity!
        rim_z = height - 0.004
        for s_side in (-1.0, 1.0):
            rc = center + perp * (s_side * (depth * 0.5 + 0.004)) + Vector((0.0, 0.0, rim_z))
            add_box(bm_bronze, rc, Vector((length + 0.072, 0.056, 0.026)), yaw_r)
        for u_side in (-1.0, 1.0):
            rc = center + tang * (u_side * (length * 0.5 + 0.004)) + Vector((0.0, 0.0, rim_z))
            add_box(bm_bronze, rc, Vector((0.056, depth + 0.072, 0.026)), yaw_r)

        # 6. Four corner vertical bronze L-bracket clamping pilasters + mid-bay structural clamping ribs!
        n_ribs = max(2, int(round(length / 1.55)) + 1)
        for ri in range(n_ribs):
            u = ((ri / (n_ribs - 1)) - 0.5) * (length - 0.03) if n_ribs > 1 else 0.0
            is_end = (ri == 0 or ri == n_ribs - 1)
            rib_w = 0.068 if is_end else 0.048
            # Front-face structural bracket pilaster
            pc_f = center + tang * u + front_n * (depth * 0.5 + 0.012) + Vector((0.0, 0.0, body_cz))
            add_box(bm_bronze, pc_f, Vector((rib_w, 0.032, body_h + 0.022)), yaw_r)
            # Corner wrap on ends
            if is_end:
                pc_e = center + tang * (math.copysign(length * 0.5 + 0.010, u)) + Vector((0.0, 0.0, body_cz))
                add_box(bm_bronze, pc_e, Vector((0.028, depth + 0.024, body_h + 0.016)), yaw_r)

        # 7. Recessed front dark drainage trough + 2 slatted bronze drainage grate rails near lower front apron!
        grate_len = max(0.60, length - 0.36)
        grate_base = center + front_n * (depth * 0.5 + 0.010) + Vector((0.0, 0.0, 0.132))
        add_box(bm_plinth, grate_base, Vector((grate_len, 0.022, 0.048)), yaw_r)
        for gi in (-0.5, 0.5):
            add_box(
                bm_bronze,
                grate_base + front_n * 0.012 + Vector((0.0, 0.0, gi * 0.020)),
                Vector((grate_len - 0.04, 0.012, 0.009)),
                yaw_r,
            )

        # 8. External satin copper-titanium horizontal irrigation supply manifold pipe + feed risers + valve collars!
        pipe_z = height - 0.112
        pipe_span = max(0.50, length - 0.32)
        p_left = center - tang * (pipe_span * 0.5) + front_n * (depth * 0.5 + 0.030) + Vector((0.0, 0.0, pipe_z))
        p_right = center + tang * (pipe_span * 0.5) + front_n * (depth * 0.5 + 0.030) + Vector((0.0, 0.0, pipe_z))
        add_tube_between(bm_pipe, tuple(p_left), tuple(p_right), radius=0.015, segs=6)
        # Twin vertical supply drop risers into floor plinth
        for end_p in (p_left, p_right):
            p_bot = Vector((end_p.x, end_p.y, 0.045))
            add_tube_between(bm_pipe, tuple(p_bot), tuple(end_p), radius=0.014, segs=6)
        # Crisp octagonal bronze manifold valve collar blocks along the horizontal pipe
        n_valves = max(2, int(round(length / 1.7)))
        for vi in range(n_valves):
            frac = (vi + 0.5) / n_valves - 0.5
            vp = center + tang * (frac * pipe_span) + front_n * (depth * 0.5 + 0.030) + Vector((0.0, 0.0, pipe_z))
            add_box(bm_bronze, vp, Vector((0.060, 0.046, 0.046)), yaw_r)

        # 9. Mounded rich volcanic Dxun humus & velvety moss soil carpet filling interior trough!
        add_box(bm_soil, center + Vector((0.0, 0.0, height - 0.012)), Vector((length - 0.10, depth - 0.10, 0.070)), yaw_r)

        # 10. Lush Layered Alpha-Cutout Planting (grass tufts, pinnate ferns, split palms, trailing vines, bromeliads & saplings!)
        wall_guard_n = front_n if has_back_wall else None
        fwd_shift = front_n * (0.16 if has_back_wall else 0.0)
        n_grass = max(2, int(round(length * 0.90)))
        for gi in range(n_grass):
            u = ((gi + 0.5) / n_grass - 0.5) * (length - 0.36)
            v = rng.uniform(-depth * 0.18, depth * 0.18)
            gp = center + tang * u + perp * v + fwd_shift * 0.5 + Vector((0.0, 0.0, height + 0.01))
            add_grass_sedge_tuft(bm_grass, gp, rng.uniform(0.78, 0.98), rng, n_cards=1)

        for i in range(n_clusters):
            u = ((i + 0.5) / n_clusters - 0.5) * (length - 0.52)
            v = rng.uniform(-depth * 0.12, depth * 0.12)
            p = center + tang * u + perp * v + fwd_shift + Vector((0.0, 0.0, height + 0.015))
            sc = rng.uniform(0.88, 1.08)
            if i % 4 == 2:
                add_onderon_bromeliad_cluster(
                    bm_fern, bm_brom, bm_grass, bm_soil, p, rng.uniform(0, 360), sc * 0.92, rng,
                    segs_v=2, add_moss=False, front_n=wall_guard_n,
                )
            elif i % 2 == 1:
                add_onderon_broadleaf_cluster(
                    bm_broad, bm_grass, bm_soil, p, rng.uniform(0, 360), sc, rng,
                    n_leaves=4, segs_v=2, add_moss=False, front_n=wall_guard_n,
                )
            else:
                add_dxun_fern_cluster(
                    bm_fern, bm_grass, bm_soil, p, rng.uniform(0, 360), sc, rng,
                    n_fronds=5, segs_v=2, add_moss=False, front_n=wall_guard_n,
                )

        # Delicate trailing Dxun vine sprigs draping softly over the room-facing bronze coping rim!
        n_vines = max(2, int(round(length * 0.70)))
        for vi in range(n_vines):
            u = ((vi + 0.5) / n_vines - 0.5) * (length - 0.45) + rng.uniform(-0.10, 0.10)
            vp = center + tang * u + front_n * (depth * 0.46) + Vector((0.0, 0.0, height + 0.015))
            vdir = (front_n * 0.52 + tang * rng.uniform(-0.22, 0.22) + Vector((0.0, 0.0, -0.82))).normalized()
            drop_l = min(height - 0.06, rng.uniform(0.30, 0.40))
            add_curved_foliage_card(
                bm_vine,
                origin=vp,
                direction=vdir,
                up_hint=front_n,
                length=drop_l,
                width=rng.uniform(0.26, 0.36),
                arch_up=0.14,
                droop_tip=0.18,
                camber=0.12,
                segs_v=2,
                segs_u=1,
            )

        for si in range(add_saplings):
            u = ((si + 0.5) / add_saplings - 0.5) * (length * 0.58)
            sp = center + tang * u + fwd_shift + Vector((0.0, 0.0, height + 0.015))
            add_onderon_sapling(
                bm_bark, bm_fern, bm_broad, bm_grass, bm_brom, bm_soil, sp,
                rng.uniform(0.88, 1.24), rng, front_n=wall_guard_n,
            )

        if colliders_out is not None:
            z_top_col = float(collider_z_max) if collider_z_max is not None else float(height + 0.55)
            colliders_out.append([
                round(float(center.x), 3),
                round(float(center.y), 3),
                round(float(length * 0.5 + 0.04), 3),
                round(float(depth * 0.5 + 0.04), 3),
                round(float(yaw_deg), 2),
                0.0,
                round(z_top_col, 2),
            ])

    def add_ith_hydroponic_wall(
        hw: dict[str, bmesh.types.BMesh],
        fol: dict[str, bmesh.types.BMesh],
        wall_center: Vector,
        normal_out: Vector,
        width: float,
        z_bot: float,
        z_top: float,
        rng: random.Random,
        n_tiers: int = 3,
        colliders_out: list[list[float]] | None = None,
        register_collider: bool = True,
    ) -> None:
        """
        Compound multi-part brand-new 3951 BBY Citadel Station Living Hydroponic Grow Wall (15+ sub-meshes!):
          - Dark anodized recessed structural backing chassis + grounding base sill plinth
          - Full recessed living velvety moss & peat hydroponic bio-mat panel
          - Outer beveled travertine architectural side pilasters + satin bronze clamping rails
          - Stepped horizontal hydroponic troughs (travertine fascia + bronze lip rail + dark drip liner + moss bed)
          - External vertical copper-titanium irrigation riser pipes + tier manifold valve collars + power conduit pipe
          - Upper cantilevered grow-light hood (beveled travertine canopy + twin bronze cantilevered gusset arms +
            dark reflector recess + precision-louvered warm-daylight grow-lamp diffuser!)
          - Lush curved alpha-cutout pinnate ferns, split tropical palms, trailing vine curtains & bromeliads!
        """
        bm_trav = hw["trav"]
        bm_bronze = hw["bronze"]
        bm_plinth = hw["plinth"]
        bm_pipe = hw["pipe"]
        bm_soil = hw["soil"]
        bm_lamp = hw["lamp"]

        bm_fern = fol["fern"]
        bm_broad = fol["broad"]
        bm_vine = fol["vine"]
        bm_brom = fol["brom"]

        nrm = normal_out.normalized()
        tang = Vector((-nrm.y, nrm.x, 0.0)).normalized()
        yaw_r = math.atan2(tang.y, tang.x)
        h_span = z_top - z_bot
        is_wide = width >= 2.0

        # 1. Dark anodized structural backing chassis & grounding base plinth
        chassis_c = wall_center + nrm * 0.024
        chassis_c.z = z_bot + h_span * 0.5
        add_box(bm_plinth, chassis_c, Vector((width + 0.02, 0.048, h_span)), yaw_r)

        sill_c = wall_center + nrm * 0.125
        sill_c.z = z_bot + 0.045
        add_box(bm_plinth, sill_c, Vector((width + 0.05, 0.23, 0.09)), yaw_r)
        add_box(bm_bronze, sill_c + Vector((0.0, 0.0, 0.056)), Vector((width + 0.07, 0.25, 0.026)), yaw_r)

        # 2. Full recessed living moss & peat hydroponic bio-mat backing panel
        back_c = wall_center + nrm * 0.068
        back_c.z = z_bot + h_span * 0.5
        add_box(bm_soil, back_c, Vector((width - 0.14, 0.052, h_span - 0.16)), yaw_r)

        # 3. Outer honed travertine side pilasters + satin bronze outer clamping rails
        for u_sgn in (-1.0, 1.0):
            pil_c = wall_center + tang * (u_sgn * (width * 0.5 - 0.045)) + nrm * 0.105
            pil_c.z = z_bot + h_span * 0.5
            if is_wide:
                add_bevel_part(bm_trav, pil_c, (0.11, 0.18, h_span - 0.04), bevel=0.012, yaw_rad=yaw_r, segs=1)
            else:
                add_box(bm_trav, pil_c, Vector((0.10, 0.17, h_span - 0.04)), yaw_r)
            # Outer satin bronze clamping rail framing the pilaster face
            rail_c = pil_c + nrm * 0.095
            add_box(bm_bronze, rail_c, Vector((0.045, 0.028, h_span - 0.08)), yaw_r)

        # 4. External vertical copper-titanium irrigation riser pipes + power conduit pipe!
        pipe_sides = (-1.0, 1.0) if is_wide else (1.0,)
        for u_sgn in pipe_sides:
            px_base = wall_center + tang * (u_sgn * (width * 0.5 + 0.022)) + nrm * 0.135
            p_b = Vector((px_base.x, px_base.y, z_bot + 0.06))
            p_t = Vector((px_base.x, px_base.y, z_top - 0.10))
            add_tube_between(bm_pipe, tuple(p_b), tuple(p_t), radius=0.015, segs=6)
        # Power conduit pipe running up right outer edge into upper grow-light hood
        pwr_base = wall_center + tang * (width * 0.5 + 0.050) + nrm * 0.095
        add_tube_between(
            bm_pipe,
            (pwr_base.x, pwr_base.y, z_bot + 0.08),
            (pwr_base.x, pwr_base.y, z_top - 0.08),
            radius=0.012,
            segs=6,
        )

        # 5. Upper cantilevered grow-light hood canopy + twin cantilevered bronze mounting arms + louvered lamp!
        hood_c = wall_center + nrm * 0.23
        hood_c.z = z_top - 0.068
        add_bevel_part(bm_trav, hood_c, (width + 0.10, 0.42, 0.125), bevel=0.014, yaw_rad=yaw_r, segs=1)
        # Front bronze fascia lip on hood
        add_box(bm_bronze, hood_c + nrm * 0.215, Vector((width + 0.11, 0.026, 0.052)), yaw_r)
        # Twin cantilevered satin bronze side mounting gusset arms
        for u_sgn in (-1.0, 1.0):
            arm_c = wall_center + tang * (u_sgn * (width * 0.5 - 0.03)) + nrm * 0.235
            arm_c.z = z_top - 0.155
            add_box(bm_bronze, arm_c, Vector((0.052, 0.34, 0.055)), yaw_r)
        # Dark recessed reflector trough + warm-daylight precision-louvered grow-lamp diffuser
        refl_c = wall_center + nrm * 0.26
        refl_c.z = z_top - 0.135
        add_box(bm_plinth, refl_c, Vector((width * 0.90, 0.20, 0.026)), yaw_r)
        lamp_c = wall_center + nrm * 0.265
        lamp_c.z = z_top - 0.152
        add_box(bm_lamp, lamp_c, Vector((width * 0.86, 0.15, 0.024)), yaw_r)

        # 6. Stepped horizontal hydroponic troughs + tier valve collars + lush alpha-cutout vertical foliage!
        for ti in range(n_tiers):
            frac = ti / max(1, n_tiers - 1) if n_tiers > 1 else 0.0
            tz = z_bot + 0.20 + frac * (h_span - 0.78)
            t_depth = 0.29 - ti * 0.020
            tc = wall_center + nrm * (t_depth * 0.5 + 0.075)
            tc.z = tz
            # Travertine trough body + satin bronze front retaining rail + dark drip lip + moss substrate
            add_box(bm_trav, tc, Vector((width - 0.14, t_depth, 0.115)), yaw_r)
            add_box(bm_bronze, tc + nrm * (t_depth * 0.5 + 0.008) + Vector((0.0, 0.0, 0.044)), Vector((width - 0.12, 0.024, 0.028)), yaw_r)
            add_box(bm_plinth, tc + nrm * (t_depth * 0.5 + 0.006) + Vector((0.0, 0.0, -0.052)), Vector((width - 0.16, 0.020, 0.018)), yaw_r)
            add_box(bm_soil, tc + Vector((0.0, 0.0, 0.054)), Vector((width - 0.20, t_depth - 0.05, 0.046)), yaw_r)

            # Irrigation manifold valve collar blocks on vertical risers feeding this tier!
            for u_sgn in pipe_sides:
                vc = wall_center + tang * (u_sgn * (width * 0.5 + 0.022)) + nrm * 0.135
                vc.z = tz
                add_box(bm_bronze, vc, Vector((0.048, 0.048, 0.052)), yaw_r)

            # Lush vertically-abundant curved alpha-cutout fern, tropical palm & trailing vine clusters!
            n_plants = max(2, int(width / 0.72))
            inner_span = max(0.28, width - 0.54)
            for pi in range(n_plants):
                u = ((pi + 0.5) / n_plants - 0.5) * inner_span + rng.uniform(-0.07, 0.07)
                u = max(-inner_span * 0.5, min(inner_span * 0.5, u))
                p = wall_center + tang * u + nrm * (t_depth * 0.52 + 0.09)
                p.z = tz + 0.055
                for fi in range(3):
                    lat = (fi - 1.0) * 0.44 + rng.uniform(-0.14, 0.14)
                    # Mix tall upward-fanning crown fronds (fi==1) with sweeping outward fronds!
                    z_up = rng.uniform(0.55, 0.85) if fi == 1 else rng.uniform(0.18, 0.46)
                    fdir = (nrm * rng.uniform(0.62, 0.92) + tang * lat + Vector((0.0, 0.0, z_up))).normalized()
                    tgt = bm_broad if (pi + fi + ti) % 3 == 1 else bm_fern
                    add_curved_foliage_card(
                        tgt,
                        origin=p + tang * rng.uniform(-0.04, 0.04),
                        direction=fdir,
                        up_hint=Vector((0.0, 0.0, 1.0)),
                        length=rng.uniform(0.50, 0.72),
                        width=rng.uniform(0.34, 0.48),
                        arch_up=0.26,
                        droop_tip=0.40,
                        camber=0.14,
                        roll_deg=rng.uniform(-20.0, 20.0),
                        segs_v=2,
                        segs_u=1,
                    )
                # Cascading trailing vine sprigs clamped strictly above z_bot + 0.08!
                max_drop = (tz - z_bot) - 0.10
                if max_drop >= 0.28:
                    p_lip = wall_center + tang * (u + rng.uniform(-0.05, 0.05)) + nrm * (t_depth + 0.05)
                    p_lip.z = tz + 0.03
                    drop_len = min(max_drop, rng.uniform(0.46, 0.68))
                    add_curved_foliage_card(
                        bm_vine,
                        origin=p_lip,
                        direction=(nrm * 0.36 + tang * rng.uniform(-0.24, 0.24) + Vector((0.0, 0.0, -0.90))).normalized(),
                        up_hint=nrm,
                        length=drop_len,
                        width=rng.uniform(0.28, 0.40),
                        arch_up=0.12,
                        droop_tip=0.20,
                        camber=0.12,
                        segs_v=2,
                        segs_u=1,
                    )
                if (pi + ti) % 4 == 1:
                    add_curved_foliage_card(
                        bm_brom,
                        origin=p + Vector((0.0, 0.0, 0.04)),
                        direction=(nrm * 0.68 + tang * rng.uniform(-0.22, 0.22) + Vector((0.0, 0.0, 0.66))).normalized(),
                        up_hint=Vector((0.0, 0.0, 1.0)),
                        length=0.42,
                        width=0.30,
                        arch_up=0.14,
                        droop_tip=0.14,
                        camber=0.12,
                        segs_v=2,
                        segs_u=1,
                    )

        # Register collider ONLY for floor-grounded or waist-high standalone walls (NEVER elevated Z > 1.0m panels!)
        if colliders_out is not None and register_collider and z_bot <= 0.70:
            col_depth = 0.40
            col_c = wall_center + nrm * (col_depth * 0.5)
            colliders_out.append([
                round(float(col_c.x), 3),
                round(float(col_c.y), 3),
                round(float(width * 0.5 + 0.06), 3),
                round(float(col_depth * 0.5 + 0.02), 3),
                round(float(math.degrees(yaw_r)), 2),
                0.0,
                round(float(z_top), 2),
            ])

    # ------------------------------------------------------------------
    # Build the 5 Exterior Atrium Planter-Bed GLBs (Alpha-Cutout Leaflets!)
    # ------------------------------------------------------------------

    def build_exterior_bed(
        cache: DxunFloraMaterialCache,
        placements: list[tuple[float, float, float, float, float, str]],
        seed: int,
    ) -> list[bpy.types.Object]:
        rng = random.Random(seed)
        bm_fern = bmesh.new()
        bm_broad = bmesh.new()
        bm_grass = bmesh.new()
        bm_brom = bmesh.new()
        bm_moss = bmesh.new()

        for dx, dy, dz, yaw, sc, kind in placements:
            pos = Vector((dx, dy, dz))
            if kind == "fern":
                add_dxun_fern_cluster(bm_fern, bm_grass, bm_moss, pos, yaw, sc, rng, n_fronds=7, segs_v=3)
            elif kind == "broadleaf":
                add_onderon_broadleaf_cluster(bm_broad, bm_grass, bm_moss, pos, yaw, sc, rng, n_leaves=5, segs_v=3)
            else:
                add_onderon_bromeliad_cluster(bm_fern, bm_brom, bm_grass, bm_moss, pos, yaw, sc, rng, segs_v=2)

        objs = []
        for name, bm, mat_k, sm, rc in [
            ("dxun_fern", bm_fern, "fern", True, False),
            ("ond_broadleaf", bm_broad, "broadleaf", True, False),
            ("dxun_grass_sedge", bm_grass, "grass_sedge", True, False),
            ("ond_bromeliad", bm_brom, "bromeliad", True, False),
            ("dxun_moss", bm_moss, "soil_moss", True, True),
        ]:
            obj = make_mesh_obj(name, bm, cache.get(mat_k), smooth=sm, recalc=rc)
            if obj is not None:
                objs.append(obj)
        return objs

    def _new_ith_bms() -> tuple[dict[str, bmesh.types.BMesh], dict[str, bmesh.types.BMesh]]:
        hw = {
            "trav": bmesh.new(),
            "bronze": bmesh.new(),
            "plinth": bmesh.new(),
            "pipe": bmesh.new(),
            "soil": bmesh.new(),
            "bark": bmesh.new(),
            "lamp": bmesh.new(),
        }
        fol = {
            "fern": bmesh.new(),
            "broad": bmesh.new(),
            "vine": bmesh.new(),
            "grass": bmesh.new(),
            "brom": bmesh.new(),
        }
        return hw, fol

    def _finalize_ith_objs(
        prefix: str,
        hw: dict[str, bmesh.types.BMesh],
        fol: dict[str, bmesh.types.BMesh],
        cache: DxunFloraMaterialCache,
    ) -> list[bpy.types.Object]:
        spec = [
            (f"{prefix}_travertine", hw["trav"], "ith_travertine", False, True),
            (f"{prefix}_bronze", hw["bronze"], "ith_bronze", False, True),
            (f"{prefix}_plinth", hw["plinth"], "ith_plinth", False, True),
            (f"{prefix}_pipes", hw["pipe"], "ith_pipe", True, True),
            (f"{prefix}_soil", hw["soil"], "soil_moss", False, True),
            (f"{prefix}_sapling_bark", hw["bark"], "sapling_bark", True, True),
            (f"{prefix}_lamp", hw["lamp"], "grow_louver", False, True),
            (f"{prefix}_fern", fol["fern"], "fern", True, False),
            (f"{prefix}_broadleaf", fol["broad"], "broadleaf", True, False),
            (f"{prefix}_vine", fol["vine"], "vine", True, False),
            (f"{prefix}_grass", fol["grass"], "grass_sedge", True, False),
            (f"{prefix}_bromeliad", fol["brom"], "bromeliad", True, False),
        ]
        out: list[bpy.types.Object] = []
        for nm, bm, mk, sm, rc in spec:
            obj = make_mesh_obj(nm, bm, cache.get(mk), smooth=sm, recalc=rc)
            if obj is not None:
                out.append(obj)
        return out

    # Registry of emitted colliders + anchors for hard 204tel doorway/NPC safety verification!
    ith_collider_registry: dict[str, tuple[tuple[float, float], list[list[float]]]] = {}

    # ------------------------------------------------------------------
    # Build the 4 `204tel` Ithorian Compound Terraforming GLBs
    # Coordinate helper: room_local = world - LYT_OFFSET!
    #   204telf LYT = (-38.0423, -94.5478, 0.0)
    #   204tele LYT = (-49.5243, -80.6540, 0.0)
    # ------------------------------------------------------------------

    def build_ith_reception_garden(cache: DxunFloraMaterialCache) -> list[bpy.types.Object]:
        """204telf Reception Hall (anchor = world (-43.64, -28.60, 0.0), room_local = (-5.5977, +65.9478, 0.0))."""
        rng = random.Random(9101)
        ax, ay = -43.64, -28.60
        def W(x: float, y: float, z: float = 0.0) -> Vector:
            return Vector((x - ax, y - ay, z))

        hw, fol = _new_ith_bms()
        cols: list[list[float]] = []

        # 1. Hero Vertical Hydroponic Living Wall grounded cleanly to floor behind receptionist (Y=-28.56, +Y)
        add_ith_hydroponic_wall(
            hw, fol,
            wall_center=W(-43.64, -28.56, 0.0), normal_out=Vector((0.0, 1.0, 0.0)),
            width=5.40, z_bot=0.00, z_top=3.20, rng=rng, n_tiers=4,
            colliders_out=cols, register_collider=True,
        )
        # 2. West & East side-wall terraced terraforming soil-test beds (front_sign=-1 faces room interior!)
        add_ith_terraforming_planter_bed(
            hw, fol,
            center=W(-49.65, -28.50, 0.0), length=4.80, depth=0.78, height=0.42, yaw_deg=90.0, rng=rng,
            n_clusters=5, add_saplings=1, front_sign=-1.0, colliders_out=cols,
        )
        add_ith_terraforming_planter_bed(
            hw, fol,
            center=W(-37.12, -28.50, 0.0), length=4.80, depth=0.78, height=0.42, yaw_deg=-90.0, rng=rng,
            n_clusters=5, add_saplings=1, front_sign=-1.0, colliders_out=cols,
        )

        ith_collider_registry["pr_tel_ith_reception_garden"] = ((ax, ay), cols)
        return _finalize_ith_objs("ith_rec", hw, fol, cache)

    def build_ith_court_gardens(cache: DxunFloraMaterialCache) -> list[bpy.types.Object]:
        """204tele Main Fountain Court (anchor = world (-43.61, -51.03, 0.0), room_local = (+5.9143, +29.6240, 0.0))."""
        rng = random.Random(9102)
        ax, ay = -43.61, -51.03
        def W(x: float, y: float, z: float = 0.0) -> Vector:
            return Vector((x - ax, y - ay, z))

        hw, fol = _new_ith_bms()
        cols: list[list[float]] = []

        # 1. Four Panoramic South Bay-Window Terraforming Soil Test Beds (strictly seated flush at Z=0.0, height=0.44m!)
        add_ith_terraforming_planter_bed(
            hw, fol,
            center=W(-46.90, -64.18, 0.0), length=4.80, depth=0.90, height=0.44, yaw_deg=0.0, rng=rng,
            n_clusters=5, add_saplings=1, front_sign=1.0, colliders_out=cols,
        )
        add_ith_terraforming_planter_bed(
            hw, fol,
            center=W(-39.10, -64.22, 0.0), length=4.60, depth=0.84, height=0.44, yaw_deg=0.0, rng=rng,
            n_clusters=5, add_saplings=1, front_sign=1.0, colliders_out=cols,
        )
        add_ith_terraforming_planter_bed(
            hw, fol,
            center=W(-54.45, -60.55, 0.0), length=4.40, depth=0.84, height=0.44, yaw_deg=-51.1, rng=rng,
            n_clusters=5, add_saplings=1, front_sign=1.0, colliders_out=cols,
        )
        add_ith_terraforming_planter_bed(
            hw, fol,
            center=W(-31.70, -60.55, 0.0), length=4.40, depth=0.84, height=0.44, yaw_deg=+51.1, rng=rng,
            n_clusters=5, add_saplings=1, front_sign=1.0, colliders_out=cols,
        )

        # 2. Three Window-Pier Vertical Living Moss & Vine Trellises grounded cleanly to floor (z_bot=0.0!)
        for px, py, nx, ny in [
            (-43.15, -64.62,  0.00, 1.00),
            (-51.35, -63.85,  0.42, 0.91),
            (-34.95, -63.85, -0.42, 0.91),
        ]:
            add_ith_hydroponic_wall(
                hw, fol,
                wall_center=W(px, py, 0.0), normal_out=Vector((nx, ny, 0.0)),
                width=1.20, z_bot=0.00, z_top=3.35, rng=rng, n_tiers=4,
                colliders_out=cols, register_collider=True,
            )

        # 3. West Blank Wall Terraforming Test Station (West solid wall Y=-50..-40, Door_29 is at -60.63,-51.41)
        add_ith_terraforming_planter_bed(
            hw, fol,
            center=W(-58.70, -43.70, 0.0), length=4.60, depth=0.96, height=0.42, yaw_deg=90.0, rng=rng,
            n_clusters=5, add_saplings=2, front_sign=-1.0, colliders_out=cols, collider_z_max=3.45, has_back_wall=True,
        )
        add_ith_hydroponic_wall(
            hw, fol,
            wall_center=W(-59.20, -43.70, 0.0), normal_out=Vector((1.0, 0.0, 0.0)),
            width=4.20, z_bot=0.40, z_top=3.45, rng=rng, n_tiers=4,
            colliders_out=cols, register_collider=False,
        )

        # 4. East Blank Wall Terraforming Test Station — FIXED!
        #    204tele is asymmetric: East Door_30 is at (-26.07, -41.67), corridor spans Y=-43.5..-40.0!
        #    Placed SOUTH along solid East wall (Y=-54..-44.5) at Y=-49.50, length=4.40 (Y=-51.70..-47.30),
        #    flush against X=-27.42 with >5.7 m clearance from Door_30!
        add_ith_terraforming_planter_bed(
            hw, fol,
            center=W(-27.94, -49.50, 0.0), length=4.40, depth=0.96, height=0.42, yaw_deg=-90.0, rng=rng,
            n_clusters=5, add_saplings=2, front_sign=-1.0, colliders_out=cols, collider_z_max=3.45, has_back_wall=True,
        )
        add_ith_hydroponic_wall(
            hw, fol,
            wall_center=W(-27.42, -49.50, 0.0), normal_out=Vector((-1.0, 0.0, 0.0)),
            width=4.00, z_bot=0.40, z_top=3.45, rng=rng, n_tiers=4,
            colliders_out=cols, register_collider=False,
        )

        # 5. Twin North-Wall Entrance Botanical Beds + Living Walls flanking Door_25 (-43.75, -37.63)
        for nx_c in (-48.10, -39.30):
            add_ith_terraforming_planter_bed(
                hw, fol,
                center=W(nx_c, -39.35, 0.0), length=3.20, depth=0.84, height=0.40, yaw_deg=180.0, rng=rng,
                n_clusters=4, add_saplings=1, front_sign=1.0, colliders_out=cols, collider_z_max=3.30, has_back_wall=True,
            )
            add_ith_hydroponic_wall(
                hw, fol,
                wall_center=W(nx_c, -38.88, 0.0), normal_out=Vector((0.0, -1.0, 0.0)),
                width=2.90, z_bot=0.38, z_top=3.30, rng=rng, n_tiers=4,
                colliders_out=cols, register_collider=False,
            )

        # 6. Two Lush Outer Corner Botanical Specimen Planters w/ saplings (far SW & SE walls!)
        add_ith_terraforming_planter_bed(
            hw, fol,
            center=W(-56.90, -55.80, 0.0), length=2.40, depth=0.86, height=0.40, yaw_deg=-72.0, rng=rng,
            n_clusters=3, add_saplings=1, front_sign=1.0, colliders_out=cols,
        )
        add_ith_terraforming_planter_bed(
            hw, fol,
            center=W(-29.10, -55.40, 0.0), length=2.40, depth=0.86, height=0.40, yaw_deg=+72.0, rng=rng,
            n_clusters=3, add_saplings=1, front_sign=1.0, colliders_out=cols,
        )

        ith_collider_registry["pr_tel_ith_court_gardens"] = ((ax, ay), cols)
        return _finalize_ith_objs("ith_crt", hw, fol, cache)

    def build_ith_chodo_sanctuary(cache: DxunFloraMaterialCache) -> list[bpy.types.Object]:
        """204tele Chodo Habat's Sanctuary (anchor = world (-60.0, -28.0, 0.0), room_local = (-10.4757, +52.6540, 0.0))."""
        rng = random.Random(9103)
        ax, ay = -60.0, -28.0
        def W(x: float, y: float, z: float = 0.0) -> Vector:
            return Vector((x - ax, y - ay, z))

        hw, fol = _new_ith_bms()
        cols: list[list[float]] = []

        # 1. Twin Vertical Living Botanical Panels cleanly centered BETWEEN the pillars (-61.8,-58.4)
        #    and the vertical blue wall light strips (-64.4,-55.7) — ZERO light-strip overlap!
        for bx in (-63.10, -57.05):
            add_ith_terraforming_planter_bed(
                hw, fol,
                center=W(bx, -21.70, 0.0), length=1.75, depth=0.72, height=0.36, yaw_deg=180.0, rng=rng,
                n_clusters=3, front_sign=1.0, colliders_out=cols, collider_z_max=2.95, has_back_wall=True,
            )
            add_ith_hydroponic_wall(
                hw, fol,
                wall_center=W(bx, -21.28, 0.0), normal_out=Vector((0.0, -1.0, 0.0)),
                width=1.65, z_bot=0.34, z_top=2.95, rng=rng, n_tiers=4,
                colliders_out=cols, register_collider=False,
            )

        # 2. East Wall Curated Onderon/Dxun Terraforming Specimen Bed (X=-52.82, Y=-31.5..-25.5, -X normal)
        add_ith_terraforming_planter_bed(
            hw, fol,
            center=W(-53.28, -28.60, 0.0), length=4.80, depth=0.82, height=0.38, yaw_deg=-90.0, rng=rng,
            n_clusters=5, add_saplings=1, front_sign=-1.0, colliders_out=cols, collider_z_max=2.95, has_back_wall=True,
        )
        add_ith_hydroponic_wall(
            hw, fol,
            wall_center=W(-52.84, -28.60, 0.0), normal_out=Vector((-1.0, 0.0, 0.0)),
            width=4.40, z_bot=0.36, z_top=2.95, rng=rng, n_tiers=4,
            colliders_out=cols, register_collider=False,
        )

        # 3. West Wall Upper Living Moss & Fern Panel cleanly ABOVE the two west plc_bench benches
        #    (benches sit at Z=0..0.95m -> mount panel Z=1.28..2.95m; register_collider=False -> NO floor collider!)
        add_ith_hydroponic_wall(
            hw, fol,
            wall_center=W(-67.55, -31.35, 0.0), normal_out=Vector((1.0, 0.0, 0.0)),
            width=3.20, z_bot=1.28, z_top=2.95, rng=rng, n_tiers=2,
            colliders_out=cols, register_collider=False,
        )

        ith_collider_registry["pr_tel_ith_chodo_sanctuary"] = ((ax, ay), cols)
        return _finalize_ith_objs("ith_cho", hw, fol, cache)

    def build_ith_vivarium_lab(cache: DxunFloraMaterialCache) -> list[bpy.types.Object]:
        """204tele Vivarium Bio-Lab (anchor = world (-27.0, -28.0, 0.0), room_local = (+22.5243, +52.6540, 0.0))."""
        rng = random.Random(9104)
        ax, ay = -27.0, -28.0
        def W(x: float, y: float, z: float = 0.0) -> Vector:
            return Vector((x - ax, y - ay, z))

        hw, fol = _new_ith_bms()
        cols: list[list[float]] = []

        # 1. North Lab Wall Full-Height Hydroponic Grow-Wall Rack (behind existing soil test mats! Y=-21.18, -Y)
        add_ith_hydroponic_wall(
            hw, fol,
            wall_center=W(-28.40, -21.20, 0.0), normal_out=Vector((0.0, -1.0, 0.0)),
            width=6.20, z_bot=0.55, z_top=2.95, rng=rng, n_tiers=3,
            colliders_out=cols, register_collider=True,
        )
        # 2. West Lab Wall Hydroponic Grow-Wall Rack (behind existing west test mats! X=-33.65, +X)
        add_ith_hydroponic_wall(
            hw, fol,
            wall_center=W(-33.62, -28.60, 0.0), normal_out=Vector((1.0, 0.0, 0.0)),
            width=6.20, z_bot=0.55, z_top=2.95, rng=rng, n_tiers=3,
            colliders_out=cols, register_collider=True,
        )
        # 3. Rich Dxun Fern & Moss Terraforming Specimen Clusters nestled along existing north/west test mats
        for sx, sy, kind, sc in [
            (-31.80, -23.10, "fern", 0.88),
            (-29.10, -22.20, "broadleaf", 0.86),
            (-26.40, -22.20, "bromeliad", 0.82),
            (-32.20, -26.20, "fern", 0.90),
            (-32.10, -30.10, "broadleaf", 0.86),
            (-31.90, -33.40, "fern", 0.92),
            (-28.50, -34.20, "bromeliad", 0.84),
        ]:
            p = W(sx, sy, 0.03)
            if kind == "fern":
                add_dxun_fern_cluster(fol["fern"], fol["grass"], hw["soil"], p, rng.uniform(0, 360), sc, rng, n_fronds=5, segs_v=2)
            elif kind == "broadleaf":
                add_onderon_broadleaf_cluster(fol["broad"], fol["grass"], hw["soil"], p, rng.uniform(0, 360), sc, rng, n_leaves=4, segs_v=2)
            else:
                add_onderon_bromeliad_cluster(fol["fern"], fol["brom"], fol["grass"], hw["soil"], p, rng.uniform(0, 360), sc, rng, segs_v=2)

        # 4. East Wall Soil-Sample Bench Planter (south of WP_party_2 (-20.31, -30.63) & >3.2m north of Door_24!)
        add_ith_terraforming_planter_bed(
            hw, fol,
            center=W(-19.52, -33.80, 0.0), length=3.00, depth=0.68, height=0.40, yaw_deg=-90.0, rng=rng,
            n_clusters=4, front_sign=-1.0, colliders_out=cols,
        )

        ith_collider_registry["pr_tel_ith_vivarium_lab"] = ((ax, ay), cols)
        return _finalize_ith_objs("ith_viv", hw, fol, cache)

    models_dir = pack_dir / "models"
    models_dir.mkdir(parents=True, exist_ok=True)
    builders = [
        ("pr_tel_dxun_bed1.glb", lambda c: build_exterior_bed(c, BED_BED1, 501), None),
        ("pr_tel_dxun_bed2.glb", lambda c: build_exterior_bed(c, BED_BED2, 502), None),
        ("pr_tel_dxun_bed3.glb", lambda c: build_exterior_bed(c, BED_BED3, 503), None),
        ("pr_tel_dxun_bed4.glb", lambda c: build_exterior_bed(c, BED_BED4, 504), None),
        ("pr_tel_dxun_bed_west.glb", lambda c: build_exterior_bed(c, BED_WEST, 505), None),
        ("pr_tel_ith_reception_garden.glb", build_ith_reception_garden, None),
        ("pr_tel_ith_court_gardens.glb", build_ith_court_gardens, None),
        ("pr_tel_ith_chodo_sanctuary.glb", build_ith_chodo_sanctuary, None),
        ("pr_tel_ith_vivarium_lab.glb", build_ith_vivarium_lab, None),
    ]

    with tempfile.TemporaryDirectory(prefix="pr_tel_dxun_") as tmp:
        cache = DxunFloraMaterialCache(Path(tmp))
        for fname, fn, min_z in builders:
            stem = Path(fname).stem
            if only_stems and stem not in only_stems:
                continue
            clear_scene()
            cache.reset_for_scene()
            objs = fn(cache)
            tri_est = sum(sum(max(1, len(p.vertices) - 2) for p in o.data.polygons) for o in objs)
            out_path = models_dir / fname
            bmin, bmax = export_odyssey_glb(objs, out_path, target_min_z=min_z)
            sz = tuple(bmax[i] - bmin[i] for i in range(3))
            kb = out_path.stat().st_size / 1024.0
            print(
                f"  [GLB] {fname:32s} | {kb:6.1f} KB | prims={len(objs):2d} | tris={tri_est:5d} | "
                f"size=({sz[0]:.2f},{sz[1]:.2f},{sz[2]:.2f}) Z=[{bmin[2]:+.2f},{bmax[2]:+.2f}]"
            )

    # ------------------------------------------------------------------
    # HARD 204tel DOORWAY & NPC COLLIDER CLEARANCE ASSERTION + TOML DUMP
    # ------------------------------------------------------------------
    print("\n=== 204tel Doorway (>=2.20m) & NPC (>=0.45m) Clearance Verification ===")
    global_min_door = (1e9, "", "", -1)
    global_min_npc = (1e9, "", "", -1)
    for resref, ((ax, ay), cols) in ith_collider_registry.items():
        for idx, c in enumerate(cols):
            cx_w, cy_w = c[0] + ax, c[1] + ay
            hx, hy, yaw_d = c[2], c[3], c[4]
            for dname, dx, dy in DOORS_204TEL:
                d = _point_to_obb_dist_2d(dx, dy, cx_w, cy_w, hx, hy, yaw_d)
                if d < global_min_door[0]:
                    global_min_door = (d, resref, dname, idx)
                assert d >= 2.20, (
                    f"DOOR CLEARANCE VIOLATION! {resref}[{idx}] @ world ({cx_w:.2f},{cy_w:.2f}) "
                    f"is only {d:.2f} m from {dname} ({dx:.2f},{dy:.2f}) (< 2.20 m)!"
                )
            for cname, nx, ny in CREATURES_204TEL_ITH:
                d = _point_to_obb_dist_2d(nx, ny, cx_w, cy_w, hx, hy, yaw_d)
                if d < global_min_npc[0]:
                    global_min_npc = (d, resref, cname, idx)
                assert d >= 0.45, (
                    f"NPC CLEARANCE VIOLATION! {resref}[{idx}] @ world ({cx_w:.2f},{cy_w:.2f}) "
                    f"is only {d:.2f} m from {cname} ({nx:.2f},{ny:.2f}) (< 0.45 m)!"
                )
        print(f"  [PASS] {resref:30s} | {len(cols):2d} colliders verified")
        print(f"         colliders = {cols}")
    print(
        f"  [SUMMARY] Min door clearance = {global_min_door[0]:.2f} m ({global_min_door[1]}[{global_min_door[3]}] <-> {global_min_door[2]}) | "
        f"Min NPC clearance = {global_min_npc[0]:.2f} m ({global_min_npc[1]}[{global_min_npc[3]}] <-> {global_min_npc[2]})"
    )


def main() -> None:
    # Handle Blender `--` argv passthrough cleanly
    argv = sys.argv[1:]
    if "--" in argv:
        argv = argv[argv.index("--") + 1:]
    ap = argparse.ArgumentParser(description="Build Telos Dxun/Onderon atrium flora & Ithorian Compound gardens")
    ap.add_argument("--textures-only", action="store_true")
    ap.add_argument("--models-only", action="store_true")
    ap.add_argument("--pack-dir", type=str, default=None)
    ap.add_argument("--only", type=str, default="", help="Optional comma-separated GLB stems to build")
    args = ap.parse_args(argv)

    pack_dir = resolve_pack_dir(args.pack_dir)
    only_stems = {s.strip() for s in args.only.split(",") if s.strip()} if args.only else None
    print(f"Target pack dir: {pack_dir}")

    if not args.models_only:
        print("=== Building 16 room-scoped 1024x1024 Dxun/Onderon botanical textures ===")
        build_all_textures(pack_dir)
    if not args.textures_only:
        print("=== Building lean closed-manifold 3D PBR flora & Ithorian terraforming GLBs ===")
        build_all_models(pack_dir, only_stems=only_stems)


if __name__ == "__main__":
    main()
