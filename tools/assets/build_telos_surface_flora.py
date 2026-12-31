#!/usr/bin/env python3
r"""
Project Redemption -- Telos IV Surface Restoration Zone (`231tel`) Botanical Flora Generator
(`tools/assets/build_telos_surface_flora.py`, Blender 4.5 CPU `-t 4`, `odyssey_z_up = true`)

Clean-room procedural 3D PBR flora & crisp individual-blade grass atlas for the sunlit
Ithorian Surface Restoration Zone (`231tel`), contrasting lush miraculous emerald life
against the blasted orbital-bombardment basalt cliffs and crystal turquoise coastal bay:

  1. `pr_tel_surf_tree_01.glb`       -- Windswept Coastal Canopy Ithorian Tree (`H ~ 7.4 m`)
  2. `pr_tel_surf_tree_02.glb`       -- Tall Terraced Ithorian Grove Tree (`H ~ 9.6 m`)
  3. `pr_tel_surf_tree_03.glb`       -- Gnarled Bluff-Edge Coastal Cypress / Banyan (`H ~ 5.8 m`)
  4. `pr_tel_surf_fern_01.glb`       -- Lush Coastal Sword-Fern Undergrowth Cluster (`H ~ 0.92 m`)
  5. `pr_tel_surf_wildflower_01.glb` -- Sunlit Coastal Wildflower & Sedge Clump (`H ~ 0.78 m`)
  6. Optional `--grass-tex`          -- 1024x1024 RGBA razor-crisp individual-blades-of-grass atlas
                                       (`pack/textures/pr_tel_surf_grass_atlas.png` + room-scoped
                                       `pack/textures/overrides/<room>__tel_grassfx.png`)

Standards:
  - Native Odyssey `+Z-up` (`export_yup=False`, `extras.odyssey_z_up = true`).
  - Zero sphere blobs, zero solid boxes, 0% inverted UV triangles (`signed_uv_area >= 0`).
  - Bloom-safe organic matte PBR (`albedo <= 0.68`, `metallic = 0.0`, `roughness = 0.68..0.92`).
  - 1024x1024 RGBA procedural alpha-cutout branch/frond/blossom sprays (`alphaMode = "MASK"`,
    `alphaCutoff = 0.45`, `doubleSided = true`, 14-pass alpha-bleed RGB dilation for zero dark halos).

Usage:
  "C:\Program Files\Blender Foundation\Blender 4.5\blender.exe" --background -t 4 `
      --python tools/assets/build_telos_surface_flora.py -- [--only stem1,stem2] [--pack-dir PATH]
  python tools/assets/build_telos_surface_flora.py --grass-tex [--emissive R,G,B] [--rooms r1,r2]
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


def resolve_pack_dir(cli_pack: str | None = None) -> Path:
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
# STANDALONE PNG WRITER & ALPHA-BLEED DILATION (WORKS OUTSIDE BLENDER TOO)
# ==============================================================================

def _png_chunk(tag: bytes, data: bytes) -> bytes:
    crc = zlib.crc32(tag + data) & 0xFFFFFFFF
    return struct.pack(">I", len(data)) + tag + data + struct.pack(">I", crc)


def _write_png_u8(path: Path, arr: np.ndarray) -> None:
    path.parent.mkdir(parents=True, exist_ok=True)
    u8 = np.ascontiguousarray(arr, dtype=np.uint8)
    h, w, c = u8.shape
    color_type = 6 if c == 4 else 2
    raw = np.concatenate(
        [np.zeros((h, 1), dtype=np.uint8), u8.reshape(h, w * c)],
        axis=1,
    ).tobytes()
    ihdr = struct.pack(">IIBBBBB", w, h, 8, color_type, 0, 0, 0)
    idat = zlib.compress(raw, level=7)
    with path.open("wb") as f:
        f.write(b"\x89PNG\r\n\x1a\n")
        f.write(_png_chunk(b"IHDR", ihdr))
        f.write(_png_chunk(b"IDAT", idat))
        f.write(_png_chunk(b"IEND", b""))


def _dilate_rgb(
    rgb: np.ndarray,
    alpha: np.ndarray,
    passes: int = 20,
    thresh: int = 160,
    bg_fill: tuple[float, float, float] | None = None,
    fringe_cap: float | None = None,
) -> np.ndarray:
    """Alpha-bleed RGB dilation from crisp opaque pixels into transparent pixels (zero white mip halos)."""
    cur = rgb.astype(np.float32, copy=True)
    valid = alpha >= thresh
    if fringe_cap is not None:
        # Clamp source fringe brightness gently on transparent dilation copies so bright petals never bloom white
        src_valid = valid.copy()
    else:
        src_valid = valid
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
        filled = acc[fill] / cnt[fill, None]
        if fringe_cap is not None:
            filled = np.minimum(filled, fringe_cap)
        cur[fill] = filled
        valid = valid | fill
    if bg_fill is not None:
        rem = ~valid
        if np.any(rem):
            cur[rem] = np.array(bg_fill, dtype=np.float32)
    if fringe_cap is not None:
        # Ensure ALL strictly transparent pixels stay strictly below halo cap
        trans = alpha == 0
        if np.any(trans):
            cur[trans] = np.minimum(cur[trans], fringe_cap)
    return cur


def _simple_fbm(h: int, w: int, seed: int, octaves: int = 4) -> np.ndarray:
    out = np.zeros((h, w), dtype=np.float32)
    amp = 0.5
    norm = 0.0
    rng = np.random.default_rng(seed)
    for oct_i in range(octaves):
        step = max(2, 1 << (octaves - oct_i + 1))
        gh, gw = max(2, h // step), max(2, w // step)
        grid = rng.random((gh, gw), dtype=np.float32)
        ys = np.linspace(0, gh, h, endpoint=False, dtype=np.float32)
        xs = np.linspace(0, gw, w, endpoint=False, dtype=np.float32)
        y0 = np.floor(ys).astype(np.int32) % gh
        x0 = np.floor(xs).astype(np.int32) % gw
        y1 = (y0 + 1) % gh
        x1 = (x0 + 1) % gw
        fy = (ys - np.floor(ys))[:, None]
        fx = (xs - np.floor(xs))[None, :]
        fy = fy * fy * (3.0 - 2.0 * fy)
        fx = fx * fx * (3.0 - 2.0 * fx)
        v00 = grid[y0[:, None], x0[None, :]]
        v10 = grid[y0[:, None], x1[None, :]]
        v01 = grid[y1[:, None], x0[None, :]]
        v11 = grid[y1[:, None], x1[None, :]]
        out += ((v00 * (1.0 - fx) + v10 * fx) * (1.0 - fy) + (v01 * (1.0 - fx) + v11 * fx) * fy) * amp
        norm += amp
        amp *= 0.5
    return out / max(norm, 1e-6)


# ==============================================================================
# PART 1: HIGH-RES ANALYTICAL BOTANICAL RASTERIZERS (FLOAT32 0..1 RGB)
# ==============================================================================

def _paint_twig(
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
    clip_rect: tuple[int, int, int, int] | None = None,
) -> list[tuple[float, float, float]]:
    """Draws a smooth tapered quadratic woody twig and returns sampled (x, y, tangent_ang) waypoints."""
    H, W = alpha.shape
    x_min, y_min, x_max, y_max = clip_rect if clip_rect else (2, 2, W - 2, H - 2)
    n_seg = 14
    ts = np.linspace(0.0, 1.0, n_seg + 1, dtype=np.float32)
    om = 1.0 - ts
    cx = om * om * p0[0] + 2.0 * om * ts * p_ctrl[0] + ts * ts * p1[0]
    cy = om * om * p0[1] + 2.0 * om * ts * p_ctrl[1] + ts * ts * p1[1]

    pad = max(r0, r1) + 4.0
    bx0 = max(x_min, int(math.floor(float(cx.min()) - pad)))
    bx1 = min(x_max, int(math.ceil(float(cx.max()) + pad)))
    by0 = max(y_min, int(math.floor(float(cy.min()) - pad)))
    by1 = min(y_max, int(math.ceil(float(cy.max()) + pad)))
    if bx1 > bx0 and by1 > by0:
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
            ao_buf[by0:by1, bx0:bx1] = np.where(write_m & (a_u8 > 96), 0.64 + 0.20 * best_t, ao_buf[by0:by1, bx0:bx1])
            rough_buf[by0:by1, bx0:bx1] = np.where(write_m & (a_u8 > 96), 0.88, rough_buf[by0:by1, bx0:bx1])

    pts: list[tuple[float, float, float]] = []
    for k in range(len(ts)):
        t = float(ts[k])
        tx = 2.0 * (1.0 - t) * (p_ctrl[0] - p0[0]) + 2.0 * t * (p1[0] - p_ctrl[0])
        ty = 2.0 * (1.0 - t) * (p_ctrl[1] - p0[1]) + 2.0 * t * (p1[1] - p_ctrl[1])
        pts.append((float(cx[k]), float(cy[k]), math.atan2(tx, -ty)))
    return pts


def _paint_leaflet(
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
    shape_power: float = 0.70,
    serration: float = 0.06,
    serr_freq: float = 9.0,
    rough_base: float = 0.74,
    petiole_len: float = 10.0,
    stem_col: tuple[float, float, float] = (0.24, 0.22, 0.16),
    tip_glow: tuple[float, float, float] | None = None,
    clip_rect: tuple[int, int, int, int] | None = None,
    is_grass_blade: bool = False,
) -> None:
    """Renders a crisp pointed botanical leaflet, pinna, or slender tapered grass blade."""
    H, W = alpha.shape
    x_min, y_min, x_max, y_max = clip_rect if clip_rect else (2, 2, W - 2, H - 2)
    sx_dir = math.sin(angle_rad)
    sy_dir = -math.cos(angle_rad)
    lx0 = x0 + sx_dir * petiole_len
    ly0 = y0 + sy_dir * petiole_len
    if petiole_len > 2.0:
        _paint_twig(
            rgb, alpha, hbuf, ao_buf, rough_buf,
            (x0, y0), (lx0 + sx_dir * 4.0, ly0 + sy_dir * 4.0),
            (x0 + sx_dir * petiole_len * 0.5, y0 + sy_dir * petiole_len * 0.5),
            2.3, 1.6, stem_col, col_base, z_layer - 0.015, clip_rect=clip_rect,
        )

    dx = sx_dir * length
    dy = sy_dir * length
    px = -dy * bend
    py = dx * bend
    n_seg = 12
    ts = np.linspace(0.0, 1.0, n_seg + 1, dtype=np.float32)
    cx = lx0 + dx * ts + px * (ts * ts)
    cy = ly0 + dy * ts + py * (ts * ts)

    pad = half_w_max + 7.0
    bx0 = max(x_min, int(math.floor(float(cx.min()) - pad)))
    bx1 = min(x_max, int(math.ceil(float(cx.max()) + pad)))
    by0 = max(y_min, int(math.floor(float(cy.min()) - pad)))
    by1 = min(y_max, int(math.ceil(float(cy.max()) + pad)))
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
    if is_grass_blade:
        # True grass blade profile: rooted firmly at base (t=0 -> 1.0 width), smoothly tapering to a needle point!
        t_c = np.clip(best_t, 0.0, 1.0)
        hw = np.maximum(0.65, half_w_max * np.power(np.clip(1.0 - t_c, 0.0, 1.0), 0.78) * (1.0 + 0.12 * np.sin(t_c * math.pi)))
    else:
        env = np.sin(np.clip(best_t, 0.0, 1.0) ** shape_power * math.pi * 0.96 + 0.08)
        tip_taper = np.clip((1.0 - best_t) * 3.2, 0.0, 1.0) ** 0.56
        serr = 1.0 + serration * np.sin(best_t * math.tau * serr_freq) * np.clip(best_t * 3.2, 0.0, 1.0) * np.clip((1.0 - best_t) * 3.2, 0.0, 1.0)
        hw = np.maximum(0.8, half_w_max * env * tip_taper * serr)

    cur_a = alpha[by0:by1, bx0:bx1]
    cur_h = hbuf[by0:by1, bx0:bx1]
    if not is_grass_blade:
        sh_mask = (dist <= hw + 4.5) & (dist > hw - 1.0)
        cast_sh = sh_mask & (cur_a > 140) & (cur_h < z_layer - 0.02)
        if np.any(cast_sh):
            rgb[by0:by1, bx0:bx1] = np.where(cast_sh[:, :, None], rgb[by0:by1, bx0:bx1] * 0.80, rgb[by0:by1, bx0:bx1])
            ao_buf[by0:by1, bx0:bx1] = np.where(cast_sh, ao_buf[by0:by1, bx0:bx1] * 0.84, ao_buf[by0:by1, bx0:bx1])

    inside = dist <= hw + 1.15
    if not np.any(inside):
        return

    cov = np.clip((hw - dist) / 1.35 + 0.5, 0.0, 1.0)
    a_u8 = np.clip(cov * 255.0, 0.0, 255.0).astype(np.uint8)
    u_lat = np.clip(dist / np.maximum(hw, 0.5), 0.0, 1.0)

    midrib = np.exp(-((u_lat * 6.8) ** 2)) * (1.0 - best_t * 0.35)
    if is_grass_blade:
        vein = midrib * 0.72
    else:
        lat_phase = (best_t * 10.5 - u_lat * 2.2) % 1.0
        lat_vein = np.exp(-(((lat_phase - 0.5) * 14.0) ** 2)) * (1.0 - u_lat * 0.80) * np.clip(best_t * 3.2, 0.0, 1.0)
        vein = np.clip(midrib * 0.90 + lat_vein * 0.45, 0.0, 1.0)

    fold = 0.90 + 0.12 * best_side * (1.0 - u_lat * 0.45)
    root_sh = (0.52 + 0.54 * np.clip(best_t * 1.45, 0.0, 1.0)) if is_grass_blade else (0.78 + 0.25 * np.clip(best_t * 1.4, 0.0, 1.0))
    grad = np.clip(best_t ** 0.82, 0.0, 1.0)

    c0 = np.array(col_base, dtype=np.float32)
    c1 = np.array(col_tip, dtype=np.float32)
    cv = np.array(col_vein, dtype=np.float32)
    l_rgb = (c0[None, None, :] * (1.0 - grad[:, :, None]) + c1[None, None, :] * grad[:, :, None]) * (fold * root_sh)[:, :, None]
    l_rgb = l_rgb * (1.0 - vein[:, :, None] * 0.36) + cv[None, None, :] * (vein[:, :, None] * 0.36)
    if tip_glow is not None:
        tg_m = np.clip((best_t - 0.68) * 3.0, 0.0, 1.0) * 0.36
        cg = np.array(tip_glow, dtype=np.float32)
        l_rgb = l_rgb * (1.0 - tg_m[:, :, None]) + cg[None, None, :] * tg_m[:, :, None]

    l_h = z_layer + 0.065 * (1.0 - u_lat * u_lat) + 0.05 * vein + 0.025 * best_t
    l_ao = np.clip(0.74 + 0.24 * best_t - 0.08 * (1.0 - u_lat), 0.50, 1.0)
    l_rough = np.clip(rough_base + 0.06 * (1.0 - best_t) - 0.05 * vein, 0.62, 0.90)

    write_m = inside & ((l_h >= cur_h - 0.012) | (cur_a < 128))
    if not np.any(write_m):
        return
    eff = np.where(cur_a < 16, np.where(write_m, 1.0, 0.0), np.where(write_m, cov, 0.0))
    rgb[by0:by1, bx0:bx1] = rgb[by0:by1, bx0:bx1] * (1.0 - eff[:, :, None]) + l_rgb * eff[:, :, None]
    alpha[by0:by1, bx0:bx1] = np.maximum(cur_a, np.where(write_m, a_u8, 0)).astype(np.uint8)
    hbuf[by0:by1, bx0:bx1] = np.where(write_m & (a_u8 > 96), l_h, cur_h)
    ao_buf[by0:by1, bx0:bx1] = np.where(write_m & (a_u8 > 96), l_ao, ao_buf[by0:by1, bx0:bx1])
    rough_buf[by0:by1, bx0:bx1] = np.where(write_m & (a_u8 > 96), l_rough, rough_buf[by0:by1, bx0:bx1])


def _paint_blossom(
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
    petal_sharp: float = 0.62,
    clip_rect: tuple[int, int, int, int] | None = None,
    tilt_y: float = 0.72,
    tilt_ang: float = 0.0,
    style: str = "cupped",
    calyx_col: tuple[float, float, float] = (0.12, 0.28, 0.09),
) -> None:
    """
    Renders a shaded, perspective-tilted organic botanical blossom (cupped coastal sun-poppy,
    tilted bell-orchid, or teardrop unopened bud) with overlapping shaded petals, recessed dark
    throat, golden stamens, and attached green sepal calyx -- zero flat clip-art star stamps!
    """
    H, W = alpha.shape
    x_min, y_min, x_max, y_max = clip_rect if clip_rect else (2, 2, W - 2, H - 2)

    if style == "bud":
        # Teardrop unopened coastal flower bud cradled in green calyx sepals
        _paint_leaflet(
            rgb, alpha, hbuf, ao_buf, rough_buf,
            cx, cy + radius * 0.45, radius * 1.35, tilt_ang, bend=0.06, half_w_max=radius * 0.46,
            col_base=calyx_col, col_tip=col_outer, col_vein=col_inner,
            z_layer=z_layer, shape_power=0.82, serration=0.0, rough_base=0.68,
            petiole_len=0.0, clip_rect=clip_rect,
        )
        for sgn in (-1.0, 1.0):
            _paint_leaflet(
                rgb, alpha, hbuf, ao_buf, rough_buf,
                cx, cy + radius * 0.48, radius * 0.76, tilt_ang + sgn * 0.28, bend=-sgn * 0.10,
                half_w_max=radius * 0.18, col_base=calyx_col, col_tip=(calyx_col[0] * 1.3, calyx_col[1] * 1.3, calyx_col[2] * 1.3),
                col_vein=calyx_col, z_layer=z_layer + 0.015, shape_power=0.70, serration=0.0,
                rough_base=0.74, petiole_len=0.0, clip_rect=clip_rect,
            )
        return

    # Subtle green calyx sepal cup underneath tilted blossom so flower attaches organically to stem
    if style in ("cupped", "bell"):
        for sgn in (-1.0, 0.0, 1.0):
            _paint_leaflet(
                rgb, alpha, hbuf, ao_buf, rough_buf,
                cx, cy + radius * 0.52, radius * 0.72, tilt_ang + sgn * 0.44, bend=sgn * 0.10,
                half_w_max=radius * 0.18, col_base=calyx_col,
                col_tip=(min(0.65, calyx_col[0] * 1.35), min(0.65, calyx_col[1] * 1.35), min(0.65, calyx_col[2] * 1.35)),
                col_vein=calyx_col, z_layer=z_layer - 0.03, shape_power=0.72, serration=0.0,
                rough_base=0.76, petiole_len=0.0, clip_rect=clip_rect,
            )

    # Layer individual overlapping cupped petals in foreshortened 3D perspective (back -> front!)
    ct_a, st_a = math.cos(tilt_ang), math.sin(tilt_ang)
    c_out = np.array(col_outer, dtype=np.float32)
    c_in = np.array(col_inner, dtype=np.float32)
    c_ct = np.array(col_center, dtype=np.float32)

    petal_order = []
    for k in range(n_petals):
        pa = rot_rad + (k / n_petals) * math.tau + (0.08 if k % 2 == 0 else -0.08)
        # Depth ordering by local Y (back petals behind throat, front petals cupping forward)
        depth_y = math.sin(pa)
        petal_order.append((depth_y, k, pa))
    petal_order.sort(key=lambda t: t[0])

    for depth_y, k, pa in petal_order:
        # Back petals catch warm top sunlight; lower/front cupping petals have richer shaded undersides
        p_len = radius * (1.06 if style == "bell" and depth_y > 0.1 else (0.94 + 0.12 * (k % 2)))
        p_w = radius * (0.46 if style == "cupped" else 0.36)
        # Foreshortened petal axis in image space
        lx_u = math.cos(pa)
        ly_u = math.sin(pa) * tilt_y
        # Rotate by overall blossom tilt angle
        wx = lx_u * ct_a - ly_u * st_a
        wy = lx_u * st_a + ly_u * ct_a
        plen_proj = max(radius * 0.42, p_len * math.hypot(wx, wy))
        pang = math.atan2(wx, -wy)
        # Directional light shading across flower cup (back-top petals brighter, front cupped petals deeper!)
        light_f = 1.06 - 0.16 * depth_y + 0.06 * math.cos(pa + 0.7)
        p_base = tuple(float(np.clip(c_in[c] * (0.78 + 0.12 * (1.0 - depth_y)), 0.03, 0.96)) for c in range(3))
        p_tip = tuple(float(np.clip(c_out[c] * light_f, 0.04, 0.96)) for c in range(3))
        p_vein = tuple(float(np.clip((c_in[c] * 0.6 + c_out[c] * 0.4) * (light_f + 0.06), 0.05, 0.97)) for c in range(3))
        _paint_leaflet(
            rgb, alpha, hbuf, ao_buf, rough_buf,
            cx - wx * radius * 0.06, cy - wy * radius * 0.06,
            plen_proj, pang, bend=math.copysign(0.10, wx) if abs(wx) > 0.2 else 0.04,
            half_w_max=p_w * (0.85 + 0.15 * abs(lx_u)),
            col_base=p_base, col_tip=p_tip, col_vein=p_vein,
            z_layer=z_layer + 0.02 * (depth_y + 1.0) + k * 0.004,
            shape_power=0.82 if style == "cupped" else 0.72,
            serration=0.03, rough_base=0.66, petiole_len=0.0, clip_rect=clip_rect,
        )

    # Recessed shadowed floral throat + textured stamen crown (depth anchor inside blossom!)
    pad = int(math.ceil(radius * 0.42 + 2.0))
    bx0, bx1 = max(x_min, int(cx - pad)), min(x_max, int(cx + pad))
    by0, by1 = max(y_min, int(cy - pad)), min(y_max, int(cy + pad))
    if bx1 > bx0 and by1 > by0:
        yy, xx = np.meshgrid(np.arange(by0, by1, dtype=np.float32), np.arange(bx0, bx1, dtype=np.float32), indexing="ij")
        dx, dy = xx - cx, (yy - cy) / max(0.45, tilt_y)
        r = np.sqrt(dx * dx + dy * dy)
        r_th = radius * 0.28
        inside = r <= r_th + 1.0
        if np.any(inside):
            rn = np.clip(r / max(r_th, 1.0), 0.0, 1.0)
            cov = np.clip((r_th - r) / 1.4 + 0.5, 0.0, 1.0)
            # Dark recessed bowl rim + bright golden stamen cluster dots in center
            ang_st = np.arctan2(dy, dx)
            stamen = np.clip(0.5 + 0.5 * np.cos(ang_st * 7.0), 0.0, 1.0) * np.exp(-((rn - 0.52) / 0.26) ** 2)
            dark_bowl = (1.0 - 0.42 * rn * rn)
            col = c_ct[None, None, :] * (0.62 + 0.46 * stamen[:, :, None]) * dark_bowl[:, :, None]
            cur_a = alpha[by0:by1, bx0:bx1]
            eff = np.where(inside, cov, 0.0)
            rgb[by0:by1, bx0:bx1] = rgb[by0:by1, bx0:bx1] * (1.0 - eff[:, :, None]) + col * eff[:, :, None]
            alpha[by0:by1, bx0:bx1] = np.maximum(cur_a, np.clip(cov * 255.0, 0, 255).astype(np.uint8))
            hbuf[by0:by1, bx0:bx1] = np.where(inside, z_layer + 0.055 + 0.03 * stamen, hbuf[by0:by1, bx0:bx1])
            ao_buf[by0:by1, bx0:bx1] = np.where(inside, 0.78 + 0.16 * stamen, ao_buf[by0:by1, bx0:bx1])


# ==============================================================================
# PART 2: 1024x1024 RAZOR-CRISP INDIVIDUAL BLADES OF GRASS ATLAS (`tel_grassfx`)
# ==============================================================================

def render_telos_surface_grass_atlas(
    seed: int = 23101,
    emissive_comp: tuple[float, float, float] = (1.0, 1.0, 1.0),
    max_rgb: float = 242.0,
) -> tuple[np.ndarray, np.ndarray]:
    """
    1024x1024 RGBA 2x2 razor-crisp individual-blades-of-grass atlas for Telos IV Surface (`231tel`).
    Every quadrant paints 38-58 distinct, slender, arching pointed blades of grass with clear sky
    gaps between individual blades, rich deep-emerald shadowed roots transitioning to sunlit jade &
    golden-emerald tips, 14-pass alpha-bleed RGB dilation (zero dark mip halos), and bloom-safe values.

    Quadrants (upright PNG -- `decode_override_png` flips vertically to GL bottom-up):
      - UR (x=512..1024, y=0..512):   Dense sunlit coastal emerald meadow blade fan (primary grass!)
      - LR (x=512..1024, y=512..1024): Graceful wind-swept fine coastal blade tuft (tall arching wisps!)
      - UL (x=0..512,   y=0..512):    Lush coastal meadow blades + baby serrated sword-fern shoots
      - LL (x=0..512,   y=512..1024): Sunlit meadow blades + tiny saffron-gold & sky-azure coastal blooms
    """
    S = 1024
    Q = 512
    rng = random.Random(seed)
    rgb = np.zeros((S, S, 3), dtype=np.float32)
    alpha = np.zeros((S, S), dtype=np.uint8)
    hbuf = np.zeros((S, S), dtype=np.float32)
    ao_buf = np.full((S, S), 0.85, dtype=np.float32)
    rough_buf = np.full((S, S), 0.76, dtype=np.float32)

    cap = max_rgb / 255.0

    def cal(r: float, g: float, b: float) -> tuple[float, float, float]:
        return (
            float(min(cap, max(0.02, r * emissive_comp[0]))),
            float(min(cap, max(0.02, g * emissive_comp[1]))),
            float(min(cap, max(0.02, b * emissive_comp[2]))),
        )

    # Calibrated specifically to `231tel.are` Grass_Emissive = 0x0088B118 (0x00BBGGRR ->
    # R=0.0941, G=0.6941, B=0.5333) + `231tel` sunlit directional/hemi sky lighting.
    # Pure clean 2x2 cutout atlas with strict 12px transparent gutters along ALL edges & midlines,
    # graceful wind-arched organic blades, shaded cupped coastal blooms, and zero side-bar artifacts!
    root_deep = cal(0.20, 0.24, 0.12)
    root_mid = cal(0.29, 0.35, 0.16)
    mid_emerald = cal(0.44, 0.51, 0.20)
    sun_jade = cal(0.68, 0.66, 0.24)
    gold_tip = cal(0.84, 0.72, 0.26)
    vein_hi = cal(0.76, 0.70, 0.28)
    saffron = cal(0.84, 0.56, 0.14)
    saffron_in = cal(0.88, 0.68, 0.22)
    azure_out = cal(0.38, 0.52, 0.78)
    azure_in = cal(0.56, 0.66, 0.84)

    def paint_blade_fan(
        qx0: int,
        qy0: int,
        n_back: int,
        n_mid: int,
        n_front: int,
        wind_bias: float = 0.0,
        height_scale: float = 1.0,
        include_center_hero: bool = False,
    ) -> None:
        # Strict 12px transparent gutter around every quadrant border & midline (`y_max = qy0 + Q - 8`)!
        clip = (qx0 + 12, qy0 + 12, qx0 + Q - 12, qy0 + Q - 8)
        base_y = float(qy0 + Q - 9)
        layers = [
            (n_back, 175.0, 345.0, 6.4, 10.8, root_deep, mid_emerald, 0.20),
            (n_mid, 230.0, 445.0, 5.5, 9.4, root_mid, sun_jade, 0.46),
            (n_front, 195.0, 415.0, 4.6, 8.2, mid_emerald, gold_tip, 0.72),
        ]
        for n_bl, l_lo, l_hi, w_lo, w_hi, cb, ct, zl in layers:
            for i in range(n_bl):
                frac = (i + 0.5) / n_bl
                bx = qx0 + 44.0 + frac * (Q - 88.0) + rng.uniform(-9.0, 9.0)
                rel = (bx - (qx0 + Q * 0.5)) / (Q * 0.42)
                env = 0.72 + 0.34 * max(0.0, 1.0 - rel * rel * 0.85)
                blen = rng.uniform(l_lo, l_hi) * env * height_scale
                ang = rel * 0.36 + wind_bias + rng.uniform(-0.18, 0.18)
                # Graceful organic wind-swept parabolic arch (NEVER ruler-straight sticks!)
                arch_sign = 1.0 if (rel + wind_bias * 0.8 + rng.uniform(-0.22, 0.22)) >= 0.0 else -1.0
                if rel > 0.60:
                    arch_sign = -1.0 if rng.random() < 0.35 else 1.0
                    ang = min(ang, 0.18)
                elif rel < -0.60:
                    arch_sign = 1.0 if rng.random() < 0.35 else -1.0
                    ang = max(ang, -0.18)
                bend = arch_sign * rng.uniform(0.24, 0.52) + wind_bias * 0.22
                jit = 1.0 + rng.uniform(-0.10, 0.10)
                c0 = (min(cap, cb[0] * jit), min(cap, cb[1] * jit), min(cap, cb[2] * jit))
                c1 = (min(cap, ct[0] * jit), min(cap, ct[1] * jit), min(cap, ct[2] * jit))
                _paint_leaflet(
                    rgb, alpha, hbuf, ao_buf, rough_buf,
                    bx, base_y, blen, ang, bend=bend,
                    half_w_max=rng.uniform(w_lo, w_hi),
                    col_base=c0, col_tip=c1, col_vein=vein_hi,
                    z_layer=zl + rng.uniform(0.0, 0.10),
                    petiole_len=0.0, tip_glow=gold_tip if zl > 0.4 else None,
                    clip_rect=clip, is_grass_blade=True,
                )

        if include_center_hero:
            # Natural lush central hero grass blade along x = 768 (`u = 0.750`) providing an authentic
            # 100%-opaque veined root-to-tip sampling centerline for grass.rs 2-segment geometric blades!
            _paint_leaflet(
                rgb, alpha, hbuf, ao_buf, rough_buf,
                float(qx0 + Q // 2), base_y, 442.0, 0.0, bend=0.0,
                half_w_max=9.8,
                col_base=root_deep, col_tip=gold_tip, col_vein=vein_hi,
                z_layer=0.84, petiole_len=0.0, tip_glow=gold_tip,
                clip_rect=clip, is_grass_blade=True,
            )

    # UR (x=512..1024, y=0..512): Dense sunlit arched coastal blades + natural central hero blade
    paint_blade_fan(Q, 0, n_back=20, n_mid=20, n_front=14, wind_bias=0.05, height_scale=0.95, include_center_hero=True)

    # LR (x=512..1024, y=512..1024): Wind-swept arching individual meadow blades + nodding plumes
    paint_blade_fan(Q, Q, n_back=18, n_mid=18, n_front=14, wind_bias=0.14, height_scale=0.98)

    # UL (x=0..512, y=0..512): Arching sunlit blades + 3 delicate coastal fern shoots nestled in base
    paint_blade_fan(0, 0, n_back=16, n_mid=14, n_front=10, wind_bias=-0.05, height_scale=0.90)
    clip_ul = (12, 12, Q - 12, Q - 8)
    for fi, (fx, flen, fang) in enumerate([(155.0, 305.0, -0.32), (260.0, 365.0, 0.04), (362.0, 295.0, 0.34)]):
        fbend = fang * 0.42 + (0.08 if fi == 1 else 0.0)
        dx, dy = math.sin(fang) * flen, -math.cos(fang) * flen
        px, py = -dy * fbend, dx * fbend
        _paint_leaflet(
            rgb, alpha, hbuf, ao_buf, rough_buf,
            fx, float(Q - 9), flen, fang, fbend, half_w_max=3.8,
            col_base=root_deep, col_tip=mid_emerald, col_vein=vein_hi,
            z_layer=0.62, petiole_len=0.0, clip_rect=clip_ul, is_grass_blade=True,
        )
        for pi in range(11):
            t = 0.16 + (pi / 10.0) * 0.78
            sx = fx + dx * t + px * (t * t)
            sy = (Q - 9.0) + dy * t + py * (t * t)
            tang = math.atan2(dx + 2.0 * px * t, -(dy + 2.0 * py * t))
            penv = math.sin((t ** 0.72) * math.pi)
            for side in (-1.0, 1.0):
                _paint_leaflet(
                    rgb, alpha, hbuf, ao_buf, rough_buf,
                    sx, sy, max(16.0, 54.0 * penv), tang + side * (1.0 - 0.30 * t),
                    bend=side * 0.16, half_w_max=max(4.5, 9.2 * penv),
                    col_base=root_mid, col_tip=sun_jade, col_vein=vein_hi,
                    z_layer=0.66 + fi * 0.03 + pi * 0.012,
                    petiole_len=0.0, serration=0.08, clip_rect=clip_ul,
                )

    # LL (x=0..512, y=512..1024): Arching meadow blades + shaded tilted coastal blossoms & buds!
    paint_blade_fan(0, Q, n_back=16, n_mid=15, n_front=10, wind_bias=-0.02, height_scale=0.88)
    clip_ll = (12, Q + 12, Q - 12, S - 8)
    for si, (sx, sh, sang, sbend, is_gold, bstyle, btilt) in enumerate([
        (165.0, 310.0, -0.18, -0.22, True,  "cupped", 0.68),
        (242.0, 375.0, -0.04,  0.16, False, "bell",   0.62),
        (312.0, 345.0, +0.12,  0.22, True,  "cupped", 0.74),
        (355.0, 275.0, +0.15,  0.20, False, "bud",    0.70),
        (202.0, 255.0, -0.10, -0.18, True,  "bud",    0.70),
    ]):
        _paint_leaflet(
            rgb, alpha, hbuf, ao_buf, rough_buf,
            sx, float(S - 9), sh, sang, sbend, half_w_max=3.4,
            col_base=root_mid, col_tip=sun_jade, col_vein=vein_hi,
            z_layer=0.76, petiole_len=0.0, clip_rect=clip_ll, is_grass_blade=True,
        )
        tx = sx + math.sin(sang) * sh + math.cos(sang) * sh * sbend
        ty = (S - 9.0) - math.cos(sang) * sh + math.sin(sang) * sh * sbend
        tx = max(64.0, min(Q - 56.0, tx))
        ty = max(Q + 54.0, min(S - 96.0, ty))
        _paint_blossom(
            rgb, alpha, hbuf, ao_buf, rough_buf,
            tx, ty, radius=rng.uniform(22.0, 28.0), rot_rad=rng.uniform(0.0, math.tau),
            col_outer=saffron if is_gold else azure_out,
            col_inner=saffron_in if is_gold else azure_in,
            col_center=cal(0.74, 0.56, 0.16),
            z_layer=0.88 + si * 0.02, n_petals=5 if is_gold else 6,
            clip_rect=clip_ll, tilt_y=btilt, tilt_ang=sang + sbend * 0.5,
            style=bstyle, calyx_col=root_mid,
        )

    # Hard-enforce 12px transparent gutters along ALL borders & quadrant midlines (zero bleed!)
    alpha[:, 0:10] = 0
    alpha[:, S - 10:S] = 0
    alpha[0:10, :] = 0
    alpha[S - 10:S, :] = 0
    alpha[:, Q - 6:Q + 6] = 0
    alpha[Q - 6:Q + 6, :] = 0

    # Organic micro-grain + full-canvas halo-free RGB dilation (`fringe_cap = 0.72` -> zero white fringes!)
    grain = _simple_fbm(S, S, seed + 91, 4) - 0.5
    rgb = np.clip(rgb + grain[:, :, None] * 0.04, 0.02, cap)
    rgb_dil = _dilate_rgb(
        rgb, alpha, passes=24, thresh=170,
        bg_fill=root_deep, fringe_cap=0.72,
    )
    out_rgb = np.clip(rgb_dil * 255.0, 0, max_rgb).astype(np.uint8)

    # Built-in pixel-audit invariants (guarantees zero regressions on QA blockers!)
    assert int(alpha[:, 0:10].max()) == 0, "Left border must be 100% transparent (zero side bar)"
    assert int(alpha[Q - 6:Q + 6, :].max()) == 0, "Horizontal midline gutter must be 100% transparent"
    assert int(alpha[:, Q - 6:Q + 6].max()) == 0, "Vertical midline gutter must be 100% transparent"
    assert int(out_rgb[alpha == 0].max()) <= 185, f"Transparent fringe RGB too bright: {out_rgb[alpha == 0].max()}"
    assert int(alpha[148:495, 767:769].min()) == 255, "UR central hero blade centerline must stay 100% opaque"

    return out_rgb, alpha


def build_grass_textures(
    pack_dir: Path,
    emissive: tuple[float, float, float] | None = None,
    rooms: list[str] | None = None,
) -> None:
    """
    Generates `pack/textures/pr_tel_surf_grass_atlas.png` AND room-scoped overrides
    `pack/textures/overrides/<room>__tel_grassfx.png` calibrated to `231tel.are` Grass_Emissive.
    """
    # Palette is pre-calibrated to `231tel.are` Grass_Emissive = 0x0088B118 (R=0.094, G=0.694, B=0.533).
    if emissive is not None:
        er, eg, eb = emissive
        comp = (
            float(np.clip(0.0941 / max(er, 0.04), 0.70, 1.35)),
            float(np.clip(0.6941 / max(eg, 0.15), 0.75, 1.30)),
            float(np.clip(0.5333 / max(eb, 0.12), 0.75, 1.30)),
        )
    else:
        comp = (1.0, 1.0, 1.0)

    rgb, alpha = render_telos_surface_grass_atlas(seed=23101, emissive_comp=comp)
    rgba = np.dstack([rgb, alpha])

    base_out = pack_dir / "textures" / "pr_tel_surf_grass_atlas.png"
    _write_png_u8(base_out, rgba)
    print(f"  [GRASS-TEX] {base_out} ({base_out.stat().st_size / 1024:.1f} KB, 1024x1024 RGBA)")

    ovr_dir = pack_dir / "textures" / "overrides"
    ovr_dir.mkdir(parents=True, exist_ok=True)
    # Global `tel_grassfx.png` override + room-scoped `231tel*__tel_grassfx.png` overrides
    out_global = ovr_dir / "tel_grassfx.png"
    _write_png_u8(out_global, rgba)
    print(f"  [GRASS-OVR] {out_global.name:30s} ({out_global.stat().st_size / 1024:.1f} KB)")
    target_rooms = rooms if rooms else ["231tela", "231telb", "231telc", "231teld", "231tele"]
    for room in target_rooms:
        r_clean = room.strip().lower()
        if not r_clean:
            continue
        out = ovr_dir / f"{r_clean}__tel_grassfx.png"
        _write_png_u8(out, rgba)
        print(f"  [GRASS-OVR] {out.name:30s} ({out.stat().st_size / 1024:.1f} KB)")


# ==============================================================================
# PART 3: BLENDER 4.5 3D PBR TREES, FERNS & WILDFLOWERS (`pr_tel_surf_*.glb`)
# ==============================================================================

def _build_3d_models(pack_dir: Path, only_stems: set[str] | None = None) -> None:
    import bmesh
    import bpy
    from mathutils import Euler, Matrix, Vector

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

    def _finalize_foliage_spec(
        rgb: np.ndarray,
        alpha: np.ndarray,
        hbuf: np.ndarray,
        ao_buf: np.ndarray,
        rough_buf: np.ndarray,
        seed: int,
        rough_default: float = 0.74,
        normal_strength: float = 3.6,
        alpha_cutoff: float = 0.45,
    ) -> dict:
        S = alpha.shape[0]
        grain = fbm(S, S, seed, 4) - 0.5
        rgb = np.clip(rgb + grain[:, :, None] * 0.042, 0.02, 0.68)

        nrm_raw = height_to_normal(np.clip(hbuf, 0.0, 1.0), strength=normal_strength)
        nrm_dil = dilate_cutout_rgb(nrm_raw, alpha, passes=4)
        near_n = alpha > 8
        for _ in range(3):
            near_n = (
                near_n
                | np.roll(near_n, 1, axis=0) | np.roll(near_n, -1, axis=0)
                | np.roll(near_n, 1, axis=1) | np.roll(near_n, -1, axis=1)
            )
        flat_n = np.array([0.5, 0.5, 1.0], dtype=np.float32)
        nrm = np.where(near_n[:, :, None], nrm_dil, flat_n[None, None, :])

        rgb_dil = dilate_cutout_rgb(rgb, alpha, passes=14)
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

    def _build_tree_spray_spec(
        seed: int,
        bark_dark: tuple[float, float, float],
        bark_light: tuple[float, float, float],
        leaf_deep: tuple[float, float, float],
        leaf_tip: tuple[float, float, float],
        leaf_vein: tuple[float, float, float],
        style: str = "coastal",
        rough_base: float = 0.74,
        blossom_pal: tuple[tuple[float, float, float], tuple[float, float, float], tuple[float, float, float]] | None = None,
    ) -> dict:
        """
        Synthesizes 1024x1024 RGBA compound woody twig + 28-40 individual pointed leaflets
        tailored to each Telos Surface tree species (`coastal`, `grove`, `cypress`).
        """
        S = 1024
        rng = random.Random(seed)
        rgb = np.zeros((S, S, 3), dtype=np.float32)
        alpha = np.zeros((S, S), dtype=np.uint8)
        hbuf = np.zeros((S, S), dtype=np.float32)
        ao_buf = np.full((S, S), 0.85, dtype=np.float32)
        rough_buf = np.full((S, S), rough_base, dtype=np.float32)

        def jcol(c: tuple[float, float, float], amt: float = 0.10) -> tuple[float, float, float]:
            f = 1.0 + rng.uniform(-amt, amt)
            return (
                float(np.clip(c[0] * f, 0.03, 0.66)),
                float(np.clip(c[1] * f, 0.04, 0.68)),
                float(np.clip(c[2] * f, 0.03, 0.64)),
            )

        sway = rng.uniform(-44.0, 44.0)
        main_pts = _paint_twig(
            rgb, alpha, hbuf, ao_buf, rough_buf,
            p0=(512.0, 1018.0),
            p1=(512.0 + sway * 0.55, 112.0),
            p_ctrl=(512.0 + sway, 560.0),
            r0=13.5, r1=3.0,
            col_dark=bark_dark, col_light=bark_light, z_layer=0.22,
        )

        if style == "cypress":
            # Feathered wind-swept coastal cypress / banyan multi-spray pads (denser fine feathery clusters!)
            sub_specs = [
                (2, -1.0, 355.0, 0.92, -38.0),
                (3, +1.0, 360.0, 0.90, +38.0),
                (5, -1.0, 365.0, 0.82, -32.0),
                (6, +1.0, 355.0, 0.80, +32.0),
                (8, -1.0, 315.0, 0.68, -26.0),
                (9, +1.0, 310.0, 0.66, +26.0),
                (11, -1.0, 235.0, 0.54, -18.0),
                (12, +1.0, 230.0, 0.52, +18.0),
            ]
            leaf_len_base = 122.0
            leaf_hw_base = 24.0
            shape_pow = 0.62
            serr = 0.14
            attach_slots = [3, 5, 7, 9, 11, 13]
        elif style == "grove":
            # Tall Ithorian terraced Bafforr-lineage graceful compound lanceolate fronds
            sub_specs = [
                (3, -1.0, 345.0, 0.84, -36.0),
                (4, +1.0, 345.0, 0.82, +36.0),
                (6, -1.0, 360.0, 0.72, -30.0),
                (7, +1.0, 355.0, 0.70, +30.0),
                (9, -1.0, 290.0, 0.60, -24.0),
                (10, +1.0, 285.0, 0.58, +24.0),
            ]
            leaf_len_base = 186.0
            leaf_hw_base = 33.0
            shape_pow = 0.66
            serr = 0.06
            attach_slots = [3, 6, 9, 12, 14]
        else:
            # Windswept sunlit coastal canopy laurel/banyan broad-pointed leaves
            sub_specs = [
                (3, -1.0, 345.0, 0.86, -34.0),
                (4, +1.0, 350.0, 0.84, +34.0),
                (6, -1.0, 360.0, 0.75, -28.0),
                (7, +1.0, 350.0, 0.73, +28.0),
                (9, -1.0, 285.0, 0.62, -22.0),
                (10, +1.0, 280.0, 0.60, +22.0),
            ]
            leaf_len_base = 162.0
            leaf_hw_base = 42.0
            shape_pow = 0.76
            serr = 0.05
            attach_slots = [4, 7, 10, 13]

        blossom_pts: list[tuple[float, float]] = []

        for tw_i, (m_idx, side, tw_len, sp_ang, tw_bend) in enumerate(sub_specs):
            mx, my, mang = main_pts[min(m_idx, len(main_pts) - 1)]
            ang = mang + side * sp_ang + rng.uniform(-0.08, 0.08)
            ex = max(125.0, min(S - 125.0, mx + math.sin(ang) * tw_len))
            ey = max(105.0, min(S - 140.0, my - math.cos(ang) * tw_len))
            cx = 0.5 * (mx + ex) + tw_bend
            cy = 0.5 * (my + ey) - 16.0
            sub_pts = _paint_twig(
                rgb, alpha, hbuf, ao_buf, rough_buf,
                p0=(mx, my), p1=(ex, ey), p_ctrl=(cx, cy),
                r0=max(3.6, 6.2 - tw_i * 0.35), r1=2.0,
                col_dark=bark_dark, col_light=bark_light, z_layer=0.26 + tw_i * 0.008,
            )

            for slot_k, sp_idx in enumerate(attach_slots):
                sx, sy, sang = sub_pts[min(sp_idx, len(sub_pts) - 1)]
                is_term = (slot_k == len(attach_slots) - 1)
                if is_term:
                    l_ang = sang + rng.uniform(-0.14, 0.14)
                    _paint_leaflet(
                        rgb, alpha, hbuf, ao_buf, rough_buf,
                        sx, sy, leaf_len_base * rng.uniform(0.84, 1.04), l_ang,
                        bend=side * rng.uniform(0.06, 0.16),
                        half_w_max=leaf_hw_base * rng.uniform(0.84, 1.04),
                        col_base=jcol(leaf_deep, 0.11), col_tip=jcol(leaf_tip, 0.11),
                        col_vein=leaf_vein, z_layer=0.46 + tw_i * 0.03 + slot_k * 0.02,
                        shape_power=shape_pow, serration=serr, rough_base=rough_base,
                        petiole_len=8.0 if style != "cypress" else 4.0, stem_col=bark_light,
                    )
                    blossom_pts.append((sx + math.sin(l_ang) * 32.0, sy - math.cos(l_ang) * 32.0))
                else:
                    l_side = side if (slot_k % 2 == 0) else -side
                    l_ang = sang + l_side * rng.uniform(0.54, 0.86)
                    l_len = leaf_len_base * rng.uniform(0.76, 1.08) * (0.96 - 0.045 * slot_k)
                    l_hw = leaf_hw_base * rng.uniform(0.82, 1.08)
                    _paint_leaflet(
                        rgb, alpha, hbuf, ao_buf, rough_buf,
                        sx, sy, l_len, l_ang, bend=l_side * rng.uniform(0.08, 0.18),
                        half_w_max=l_hw,
                        col_base=jcol(leaf_deep, 0.12), col_tip=jcol(leaf_tip, 0.12),
                        col_vein=leaf_vein, z_layer=0.36 + tw_i * 0.03 + slot_k * 0.022,
                        shape_power=shape_pow, serration=serr, rough_base=rough_base,
                        petiole_len=9.0 if style != "cypress" else 4.0, stem_col=bark_light,
                    )
                    if slot_k in (1, 2, 3):
                        o_ang = sang - l_side * rng.uniform(0.60, 0.90)
                        _paint_leaflet(
                            rgb, alpha, hbuf, ao_buf, rough_buf,
                            sx, sy, l_len * 0.86, o_ang, bend=-l_side * rng.uniform(0.06, 0.15),
                            half_w_max=l_hw * 0.88,
                            col_base=jcol(leaf_deep, 0.12), col_tip=jcol(leaf_tip, 0.12),
                            col_vein=leaf_vein, z_layer=0.34 + tw_i * 0.03 + slot_k * 0.022,
                            shape_power=shape_pow, serration=serr, rough_base=rough_base,
                            petiole_len=8.0 if style != "cypress" else 4.0, stem_col=bark_light,
                        )

        # Crown leaflets along upper central stem + terminal apex
        for m_slot, side_l in [(5, +1.0), (8, -1.0), (11, +1.0), (12, -1.0), (13, +1.0), (14, 0.0)]:
            mx, my, mang = main_pts[m_slot]
            l_ang = mang + (side_l * rng.uniform(0.42, 0.72) if side_l != 0.0 else rng.uniform(-0.12, 0.12))
            _paint_leaflet(
                rgb, alpha, hbuf, ao_buf, rough_buf,
                mx, my, leaf_len_base * (0.94 if side_l == 0.0 else rng.uniform(0.78, 1.02)),
                l_ang, bend=side_l * 0.12, half_w_max=leaf_hw_base * rng.uniform(0.84, 1.04),
                col_base=jcol(leaf_deep, 0.10), col_tip=jcol(leaf_tip, 0.10),
                col_vein=leaf_vein, z_layer=0.72 + (m_slot - 5) * 0.022,
                shape_power=shape_pow, serration=serr, rough_base=rough_base,
                petiole_len=8.0 if style != "cypress" else 4.0, stem_col=bark_light,
            )
            if m_slot >= 11:
                blossom_pts.append((mx + math.sin(l_ang) * 28.0, my - math.cos(l_ang) * 28.0))

        if blossom_pal is not None:
            c_out, c_in, c_ct = blossom_pal
            for bi, (bx, by) in enumerate(blossom_pts[:8]):
                _paint_blossom(
                    rgb, alpha, hbuf, ao_buf, rough_buf,
                    bx + rng.uniform(-16.0, 16.0), by + rng.uniform(-16.0, 16.0),
                    radius=rng.uniform(26.0, 38.0), rot_rad=rng.uniform(0.0, math.tau),
                    col_outer=c_out, col_inner=c_in, col_center=c_ct,
                    z_layer=0.92 + bi * 0.005, n_petals=5,
                )

        return _finalize_foliage_spec(rgb, alpha, hbuf, ao_buf, rough_buf, seed + 131, rough_default=rough_base)

    def _build_fern_frond_spec(
        seed: int,
        col_base: tuple[float, float, float],
        col_tip: tuple[float, float, float],
        col_vein: tuple[float, float, float],
        tip_glow: tuple[float, float, float] | None = None,
    ) -> dict:
        """1024x1024 RGBA serrated 33-leaflet coastal sword-fern frond atlas."""
        S = 1024
        rng = random.Random(seed)
        rgb = np.zeros((S, S, 3), dtype=np.float32)
        alpha = np.zeros((S, S), dtype=np.uint8)
        hbuf = np.zeros((S, S), dtype=np.float32)
        ao_buf = np.full((S, S), 0.85, dtype=np.float32)
        rough_buf = np.full((S, S), 0.76, dtype=np.float32)

        x0, y0 = 512.0, 1023.0
        flen = 985.0
        ang = 0.022
        bend = -0.048
        # Thick mossy basal stipe anchoring solidly right to bottom pixel y=1023 (zero stem air-gap!)
        _paint_leaflet(
            rgb, alpha, hbuf, ao_buf, rough_buf,
            x0, y0, 195.0, ang, bend * 0.2, half_w_max=19.0,
            col_base=(0.08, 0.14, 0.05), col_tip=col_base, col_vein=col_vein,
            z_layer=0.28, shape_power=0.35, serration=0.0, rough_base=0.88,
            petiole_len=0.0, is_grass_blade=True, clip_rect=(2, 2, S - 2, S),
        )
        _paint_leaflet(
            rgb, alpha, hbuf, ao_buf, rough_buf,
            x0, y0, flen, ang, bend, half_w_max=12.5,
            col_base=(0.07, 0.15, 0.05),
            col_tip=col_vein, col_vein=col_vein,
            z_layer=0.26, shape_power=0.42, serration=0.0, rough_base=0.84,
            petiole_len=0.0, is_grass_blade=True, clip_rect=(2, 2, S - 2, S),
        )

        dx, dy = math.sin(ang) * flen, -math.cos(ang) * flen
        px, py = -dy * bend, dx * bend
        n_pairs = 16
        for i in range(n_pairs):
            t = 0.07 + (i / (n_pairs - 1)) * 0.86
            sx = x0 + dx * t + px * (t * t)
            sy = y0 + dy * t + py * (t * t)
            tx = dx + 2.0 * px * t
            ty = dy + 2.0 * py * t
            tang = math.atan2(tx, -ty)
            env = math.sin((t ** 0.66) * math.pi) * (1.02 - 0.16 * t)
            plen = max(62.0, 405.0 * env)
            phw = max(12.5, 28.5 * (0.45 + 0.55 * env))
            for side in (-1.0, 1.0):
                off_t = 0.009 * side
                px0, py0 = sx + tx * off_t, sy + ty * off_t
                pang = tang + side * (1.08 - 0.34 * t) + rng.uniform(-0.04, 0.04)
                jit = 1.0 + rng.uniform(-0.09, 0.09)
                cb = tuple(min(0.65, col_base[c] * jit) for c in range(3))
                ct = tuple(min(0.67, (col_base[c] * (1.0 - 0.35 * t) + col_tip[c] * (0.65 + 0.35 * t)) * jit) for c in range(3))
                _paint_leaflet(
                    rgb, alpha, hbuf, ao_buf, rough_buf,
                    px0, py0, plen * rng.uniform(0.94, 1.05), pang, bend=side * 0.15,
                    half_w_max=phw, col_base=cb, col_tip=ct, col_vein=col_vein,
                    z_layer=0.36 + i * 0.024 + (0.008 if side > 0 else 0.0),
                    shape_power=0.66, serration=0.14, serr_freq=8.5, rough_base=0.75,
                    petiole_len=0.0, tip_glow=tip_glow,
                )

        tip_x = x0 + dx * 0.94 + px * (0.94 ** 2)
        tip_y = y0 + dy * 0.94 + py * (0.94 ** 2)
        _paint_leaflet(
            rgb, alpha, hbuf, ao_buf, rough_buf,
            tip_x, tip_y, 74.0, ang, bend=0.04, half_w_max=15.0,
            col_base=col_base, col_tip=col_tip, col_vein=col_vein,
            z_layer=0.84, shape_power=0.70, serration=0.08, rough_base=0.74, petiole_len=0.0,
        )
        return _finalize_foliage_spec(rgb, alpha, hbuf, ao_buf, rough_buf, seed + 19, rough_default=0.76)

    def _build_wildflower_spray_spec(
        seed: int,
        bloom_outer: tuple[float, float, float],
        bloom_inner: tuple[float, float, float],
        bloom_center: tuple[float, float, float],
        n_petals: int = 5,
        flower_style: str = "cupped",
    ) -> dict:
        """
        1024x1024 RGBA coastal sunlit wildflower spray: arching emerald blades, curved stems,
        and varied shaded perspective-tilted blossoms + unopened buds (zero flat clip-art stars!).
        """
        S = 1024
        rng = random.Random(seed)
        rgb = np.zeros((S, S, 3), dtype=np.float32)
        alpha = np.zeros((S, S), dtype=np.uint8)
        hbuf = np.zeros((S, S), dtype=np.float32)
        ao_buf = np.full((S, S), 0.85, dtype=np.float32)
        rough_buf = np.full((S, S), 0.70, dtype=np.float32)

        # Arching sunlit emerald basal blades framing the floral stalks right down to y=1022
        for i in range(18):
            bx = 195.0 + (i / 17.0) * 634.0 + rng.uniform(-16.0, 16.0)
            rel = (bx - 512.0) / 320.0
            blen = rng.uniform(370.0, 690.0) * (0.76 + 0.28 * max(0.0, 1.0 - rel * rel))
            ang = rel * 0.44 + rng.uniform(-0.16, 0.16)
            _paint_leaflet(
                rgb, alpha, hbuf, ao_buf, rough_buf,
                bx, 1022.0, blen, ang, bend=ang * 0.46 + rng.uniform(-0.14, 0.14),
                half_w_max=rng.uniform(11.0, 18.0),
                col_base=(0.06, 0.19, 0.07), col_tip=(0.19, 0.39, 0.13), col_vein=(0.32, 0.50, 0.20),
                z_layer=0.22 + (i % 4) * 0.04, petiole_len=0.0, is_grass_blade=True,
                clip_rect=(6, 6, S - 6, S),
            )

        # 8 varied curved floral stalks carrying mixed full blooms, tilted 3/4 cups & unopened buds!
        stalk_specs = [
            # (sx, slen, sang, sbend, brad, style, tilt_y, npet)
            (455.0, 650.0, -0.34, -0.22, 74.0, flower_style, 0.62, n_petals),
            (486.0, 810.0, -0.17, -0.14, 92.0, flower_style, 0.78, n_petals),
            (512.0, 890.0,  0.02,  0.10, 96.0, flower_style, 0.86, n_petals + 1),
            (538.0, 790.0,  0.19,  0.16, 86.0, flower_style, 0.68, n_petals),
            (566.0, 630.0,  0.35,  0.22, 72.0, flower_style, 0.60, n_petals),
            (474.0, 540.0, -0.14, -0.16, 58.0, "bud",        0.72, n_petals),
            (548.0, 525.0,  0.16,  0.18, 56.0, "bud",        0.72, n_petals),
            (504.0, 665.0, -0.05,  0.12, 78.0, flower_style, 0.72, n_petals),
        ]
        for idx, (sx, slen, sang, sbend, brad, bstyle, btilt, npet) in enumerate(stalk_specs):
            _paint_leaflet(
                rgb, alpha, hbuf, ao_buf, rough_buf,
                sx, 1022.0, slen, sang, sbend, half_w_max=7.2,
                col_base=(0.07, 0.21, 0.08), col_tip=(0.17, 0.36, 0.12), col_vein=(0.29, 0.48, 0.18),
                z_layer=0.44 + idx * 0.02, petiole_len=0.0, is_grass_blade=True,
                clip_rect=(6, 6, S - 6, S),
            )
            mid_t = 0.54
            mx = sx + math.sin(sang) * slen * mid_t + math.cos(sang) * slen * sbend * (mid_t * mid_t)
            my = 1022.0 - math.cos(sang) * slen * mid_t + math.sin(sang) * slen * sbend * (mid_t * mid_t)
            for side in (-1.0, 1.0):
                _paint_leaflet(
                    rgb, alpha, hbuf, ao_buf, rough_buf,
                    mx, my, 96.0, sang + side * 0.68, bend=side * 0.18, half_w_max=19.0,
                    col_base=(0.08, 0.23, 0.08), col_tip=(0.20, 0.41, 0.14), col_vein=(0.34, 0.52, 0.22),
                    z_layer=0.48 + idx * 0.02, petiole_len=0.0,
                )
            tx = sx + math.sin(sang) * slen + math.cos(sang) * slen * sbend
            ty = 1022.0 - math.cos(sang) * slen + math.sin(sang) * slen * sbend
            tx = max(brad + 24.0, min(S - brad - 24.0, tx))
            ty = max(brad + 24.0, min(S - 180.0, ty))
            _paint_blossom(
                rgb, alpha, hbuf, ao_buf, rough_buf,
                tx, ty, radius=brad * rng.uniform(0.92, 1.08), rot_rad=rng.uniform(0.0, math.tau),
                col_outer=bloom_outer, col_inner=bloom_inner, col_center=bloom_center,
                z_layer=0.72 + idx * 0.03, n_petals=npet,
                tilt_y=btilt, tilt_ang=sang + sbend * 0.55,
                style=bstyle, calyx_col=(0.10, 0.26, 0.09),
            )
            # For azure bell-orchids, add a companion smaller sub-floret along the upper stem!
            if flower_style == "bell" and bstyle == "bell" and idx in (1, 2, 3):
                ft = 0.78
                fx = sx + math.sin(sang) * slen * ft + math.cos(sang) * slen * sbend * (ft * ft) + (28.0 if idx % 2 else -28.0)
                fy = 1022.0 - math.cos(sang) * slen * ft + math.sin(sang) * slen * sbend * (ft * ft)
                _paint_blossom(
                    rgb, alpha, hbuf, ao_buf, rough_buf,
                    fx, fy, radius=brad * 0.62, rot_rad=rng.uniform(0.0, math.tau),
                    col_outer=bloom_outer, col_inner=bloom_inner, col_center=bloom_center,
                    z_layer=0.76 + idx * 0.03, n_petals=npet,
                    tilt_y=0.64, tilt_ang=sang + (0.45 if idx % 2 else -0.45),
                    style="bell", calyx_col=(0.10, 0.26, 0.09),
                )

        return _finalize_foliage_spec(rgb, alpha, hbuf, ao_buf, rough_buf, seed + 59, rough_default=0.70)

    def _build_sedge_tuft_spec(seed: int) -> dict:
        """1024x1024 RGBA sunlit coastal meadow grass/sedge collar card for wildflower undergrowth base."""
        S = 1024
        rng = random.Random(seed)
        rgb = np.zeros((S, S, 3), dtype=np.float32)
        alpha = np.zeros((S, S), dtype=np.uint8)
        hbuf = np.zeros((S, S), dtype=np.float32)
        ao_buf = np.full((S, S), 0.85, dtype=np.float32)
        rough_buf = np.full((S, S), 0.78, dtype=np.float32)

        for i in range(28):
            frac = (i + 0.5) / 28.0
            bx = 140.0 + frac * 744.0 + rng.uniform(-16.0, 16.0)
            rel = (bx - 512.0) / 380.0
            env = 0.72 + 0.34 * max(0.0, 1.0 - rel * rel)
            blen = rng.uniform(430.0, 880.0) * env
            ang = rel * 0.52 + rng.uniform(-0.18, 0.18)
            jit = 1.0 + rng.uniform(-0.11, 0.11)
            _paint_leaflet(
                rgb, alpha, hbuf, ao_buf, rough_buf,
                bx, 1018.0, blen, ang, bend=ang * 0.48 + rng.uniform(-0.12, 0.12),
                half_w_max=rng.uniform(11.0, 18.0),
                col_base=(min(0.64, 0.06 * jit), min(0.66, 0.19 * jit), min(0.60, 0.07 * jit)),
                col_tip=(min(0.64, 0.24 * jit), min(0.66, 0.44 * jit), min(0.60, 0.14 * jit)),
                col_vein=(0.38, 0.56, 0.22),
                z_layer=0.22 + (i % 6) * 0.08, petiole_len=0.0,
                tip_glow=(0.46, 0.54, 0.18), is_grass_blade=True,
            )
        return _finalize_foliage_spec(rgb, alpha, hbuf, ao_buf, rough_buf, seed + 71, rough_default=0.77)

    class SurfaceFloraMaterialCache:
        def __init__(self, tmp_dir: Path):
            self.tmp_dir = tmp_dir
            self._specs: dict[str, dict] = {}
            self._mats: dict[str, bpy.types.Material] = {}
            self._build_specs()

        def reset_for_scene(self) -> None:
            self._mats.clear()

        def get(self, key: str) -> bpy.types.Material:
            if key not in self._mats:
                self._mats[key] = make_pbr_mat(f"pr_tel_surf_{key}", self.tmp_dir, **self._specs[key])
            return self._mats[key]

        def _make_bark(
            self,
            seed: int,
            base_rgb: tuple[float, float, float],
            ridge_rgb: tuple[float, float, float],
            moss_rgb: tuple[float, float, float],
            moss_amt: float = 0.24,
            furrow_freq: float = 16.0,
        ) -> dict:
            """
            Crisp 1024x1024 organic weathered bark PBR map: interlocking diamond bark plates,
            multi-scale domain-warped fissures (zero vertical zebra-striping!), weathered knot/burl
            whorls, transverse lenticel cracks, pale coastal lichen flecks & mossy crevices.
            """
            S = 1024
            yy, xx = np.mgrid[0:S, 0:S].astype(np.float32) / S
            n_macro = fbm(S, S, seed, 5)
            n_mid = fbm(S, S, seed + 19, 5)
            n_fine = fbm(S, S, seed + 41, 4)
            grain = brushed_noise(S, S, seed + 37, horiz=False)
            lenticel = brushed_noise(S, S, seed + 61, horiz=True)

            # Two intersecting slightly diagonal domain-warped fissure fields -> natural diamond bark plates!
            wx1 = xx + 0.11 * (n_macro - 0.5) + 0.045 * (n_mid - 0.5) + 0.12 * yy
            wx2 = xx + 0.10 * (n_mid - 0.5) - 0.05 * (n_macro - 0.5) - 0.10 * yy
            f1 = 0.5 + 0.5 * np.sin(wx1 * math.tau * furrow_freq + n_mid * 6.5)
            f2 = 0.5 + 0.5 * np.sin(wx2 * math.tau * (furrow_freq * 0.72) + n_macro * 7.2)
            # Break vertical continuity into realistic flaky bark scales along Y
            plate_breaks = 0.5 + 0.5 * np.sin((yy * 9.0 + n_macro * 2.4) * math.tau)
            ridge_field = np.minimum(f1, 0.35 + 0.65 * f2) * (0.76 + 0.24 * plate_breaks)
            crevice = np.clip(1.0 - ridge_field, 0.0, 1.0) ** 1.45

            # Organic weathered branch-scar knots / burls (4 periodic wrapped whorls)
            rng_k = random.Random(seed + 83)
            knot_h = np.zeros((S, S), dtype=np.float32)
            knot_dark = np.zeros((S, S), dtype=np.float32)
            for _ in range(4):
                kx, ky = rng_k.uniform(0.15, 0.85), rng_k.uniform(0.15, 0.85)
                dx = ((xx - kx + 0.5) % 1.0) - 0.5
                dy = (((yy - ky + 0.5) % 1.0) - 0.5) * 0.62
                kr = np.sqrt(dx * dx + dy * dy)
                ring_w = np.exp(-((kr / 0.055) ** 2))
                rings = 0.5 + 0.5 * np.cos(kr * 130.0)
                knot_h += ring_w * (0.22 * rings - 0.12 * np.exp(-((kr / 0.022) ** 2)))
                knot_dark = np.maximum(knot_dark, np.exp(-((kr / 0.026) ** 2)) * 0.55)

            # Transverse bark lenticel splits & weathered peel
            lent_cracks = np.clip((lenticel - 0.66) * 4.0, 0.0, 1.0) * (1.0 - crevice) * 0.22
            h = np.clip(
                0.58 - 0.40 * crevice + 0.11 * grain + 0.09 * n_fine - lent_cracks + knot_h,
                0.04, 0.98,
            )

            # Moss tucked organically into deep humid crevices + subtle pale-sage coastal lichen patches
            moss_mask = np.clip((n_macro * 0.6 + n_mid * 0.4 - 0.48) * 3.4, 0.0, 1.0) * (0.45 + 0.55 * crevice) * moss_amt
            lichen_mask = np.clip((n_fine - 0.67) * 5.2, 0.0, 1.0) * (1.0 - crevice * 0.8) * 0.16
            lichen_col = (0.44, 0.47, 0.40)

            alb = np.zeros((S, S, 3), dtype=np.float32)
            for c in range(3):
                bcol = base_rgb[c] * (0.64 + 0.46 * (1.0 - crevice)) + (ridge_rgb[c] - base_rgb[c]) * (1.0 - crevice) * 0.50
                bcol = bcol * (0.85 + 0.26 * grain) * (1.0 - 0.50 * crevice) * (1.0 - knot_dark * 0.45)
                bcol = bcol * (1.0 - lent_cracks * 0.55)
                bcol = bcol * (1.0 - moss_mask) + moss_rgb[c] * moss_mask
                bcol = bcol * (1.0 - lichen_mask) + lichen_col[c] * lichen_mask
                alb[:, :, c] = np.clip(bcol, 0.035, 0.66)

            orm = np.zeros((S, S, 3), dtype=np.float32)
            orm[:, :, 0] = np.clip(0.96 - 0.58 * crevice - knot_dark * 0.22, 0.26, 1.0)
            orm[:, :, 1] = np.clip(0.84 + 0.11 * crevice - 0.06 * grain, 0.74, 0.96)
            orm[:, :, 2] = 0.0
            return dict(
                albedo=np.clip(alb * 255.0, 0, 255).astype(np.uint8),
                normal=height_to_normal(h, strength=5.4),
                orm=np.clip(orm * 255.0, 0, 255).astype(np.uint8),
            )

        def _make_humus(self, seed: int) -> dict:
            S = 512
            n_m = fbm(S, S, seed, 5)
            n_f = fbm(S, S, seed + 29, 4)
            rng = np.random.default_rng(seed + 43)
            mic = rng.random((S, S)).astype(np.float32)
            moss_m = np.clip((n_m * 0.55 + n_f * 0.45 - 0.35) * 3.0, 0.0, 1.0)
            h = np.clip(0.30 + 0.24 * n_f + 0.18 * moss_m + 0.12 * mic, 0.05, 0.95)
            alb = np.zeros((S, S, 3), dtype=np.float32)
            soil = (0.14, 0.11, 0.075)
            moss = (0.08, 0.24, 0.09)
            for c in range(3):
                col = (soil[c] * (1.0 - moss_m) + moss[c] * moss_m) * (0.78 + 0.36 * n_f)
                alb[:, :, c] = np.clip(col, 0.03, 0.46)
            orm = np.zeros((S, S, 3), dtype=np.float32)
            orm[:, :, 0] = np.clip(0.65 + 0.30 * n_f, 0.38, 1.0)
            orm[:, :, 1] = np.clip(0.86 + 0.08 * (1.0 - mic), 0.78, 0.96)
            orm[:, :, 2] = 0.0
            return dict(
                albedo=np.clip(alb * 255.0, 0, 255).astype(np.uint8),
                normal=height_to_normal(h, strength=4.0),
                orm=np.clip(orm * 255.0, 0, 255).astype(np.uint8),
            )

        def _build_specs(self) -> None:
            # Tree 01: Windswept coastal canopy (warm silver-ochre bark + sunlit emerald/jade canopy)
            self._specs["bark_coast"] = self._make_bark(
                seed=2311,
                base_rgb=(0.34, 0.28, 0.22),
                ridge_rgb=(0.49, 0.43, 0.35),
                moss_rgb=(0.15, 0.28, 0.14),
                moss_amt=0.26,
                furrow_freq=17.0,
            )
            self._specs["leaf_coast_deep"] = _build_tree_spray_spec(
                seed=2312,
                bark_dark=(0.24, 0.19, 0.15),
                bark_light=(0.38, 0.32, 0.25),
                leaf_deep=(0.07, 0.22, 0.10),
                leaf_tip=(0.18, 0.38, 0.15),
                leaf_vein=(0.33, 0.50, 0.22),
                style="coastal",
                rough_base=0.73,
            )
            self._specs["leaf_coast_sun"] = _build_tree_spray_spec(
                seed=2313,
                bark_dark=(0.26, 0.21, 0.16),
                bark_light=(0.42, 0.36, 0.28),
                leaf_deep=(0.14, 0.33, 0.13),
                leaf_tip=(0.34, 0.50, 0.19),
                leaf_vein=(0.48, 0.60, 0.28),
                style="coastal",
                rough_base=0.69,
            )

            # Tree 02: Tall terraced Ithorian grove tree (fluted silver-ash bark + feathered jade-emerald sprays + subtle ivory blossoms)
            self._specs["bark_grove"] = self._make_bark(
                seed=2321,
                base_rgb=(0.36, 0.34, 0.30),
                ridge_rgb=(0.51, 0.49, 0.44),
                moss_rgb=(0.14, 0.30, 0.15),
                moss_amt=0.34,
                furrow_freq=20.0,
            )
            self._specs["leaf_grove_deep"] = _build_tree_spray_spec(
                seed=2322,
                bark_dark=(0.25, 0.23, 0.20),
                bark_light=(0.40, 0.38, 0.33),
                leaf_deep=(0.06, 0.23, 0.12),
                leaf_tip=(0.16, 0.40, 0.19),
                leaf_vein=(0.32, 0.52, 0.27),
                style="grove",
                rough_base=0.74,
            )
            self._specs["leaf_grove_crown"] = _build_tree_spray_spec(
                seed=2323,
                bark_dark=(0.28, 0.26, 0.22),
                bark_light=(0.44, 0.41, 0.36),
                leaf_deep=(0.14, 0.35, 0.17),
                leaf_tip=(0.33, 0.52, 0.23),
                leaf_vein=(0.48, 0.62, 0.32),
                style="grove",
                rough_base=0.70,
                blossom_pal=((0.62, 0.55, 0.34), (0.67, 0.64, 0.46), (0.68, 0.58, 0.22)),
            )

            # Tree 03: Gnarled bluff-edge coastal cypress / banyan (warm cinnamon-umber furrowed bark + layered ocean-emerald plumes)
            self._specs["bark_cypress"] = self._make_bark(
                seed=2331,
                base_rgb=(0.31, 0.20, 0.14),
                ridge_rgb=(0.46, 0.32, 0.22),
                moss_rgb=(0.16, 0.27, 0.14),
                moss_amt=0.22,
                furrow_freq=22.0,
            )
            self._specs["leaf_cypress_deep"] = _build_tree_spray_spec(
                seed=2332,
                bark_dark=(0.24, 0.15, 0.10),
                bark_light=(0.38, 0.26, 0.18),
                leaf_deep=(0.06, 0.20, 0.12),
                leaf_tip=(0.14, 0.34, 0.18),
                leaf_vein=(0.26, 0.45, 0.26),
                style="cypress",
                rough_base=0.77,
            )
            self._specs["leaf_cypress_sun"] = _build_tree_spray_spec(
                seed=2333,
                bark_dark=(0.26, 0.17, 0.11),
                bark_light=(0.41, 0.29, 0.20),
                leaf_deep=(0.12, 0.30, 0.16),
                leaf_tip=(0.28, 0.46, 0.22),
                leaf_vein=(0.42, 0.56, 0.30),
                style="cypress",
                rough_base=0.72,
            )

            # Undergrowth ferns & wildflowers
            self._specs["humus_moss"] = self._make_humus(seed=2340)
            self._specs["fiddlehead_green"] = self._make_bark(
                seed=2349,
                base_rgb=(0.14, 0.28, 0.09),
                ridge_rgb=(0.24, 0.42, 0.14),
                moss_rgb=(0.30, 0.46, 0.16),
                moss_amt=0.35,
                furrow_freq=10.0,
            )
            self._specs["fern_mature"] = _build_fern_frond_spec(
                seed=2341,
                col_base=(0.06, 0.21, 0.08),
                col_tip=(0.18, 0.40, 0.14),
                col_vein=(0.34, 0.52, 0.22),
                tip_glow=(0.36, 0.46, 0.16),
            )
            self._specs["fern_young"] = _build_fern_frond_spec(
                seed=2342,
                col_base=(0.11, 0.29, 0.10),
                col_tip=(0.31, 0.52, 0.17),
                col_vein=(0.46, 0.62, 0.26),
                tip_glow=(0.48, 0.58, 0.20),
            )
            self._specs["sedge_collar"] = _build_sedge_tuft_spec(seed=2350)
            self._specs["wildflower_gold"] = _build_wildflower_spray_spec(
                seed=2351,
                bloom_outer=(0.64, 0.42, 0.09),
                bloom_inner=(0.68, 0.56, 0.18),
                bloom_center=(0.54, 0.24, 0.06),
                n_petals=5,
                flower_style="cupped",
            )
            self._specs["wildflower_azure"] = _build_wildflower_spray_spec(
                seed=2352,
                bloom_outer=(0.22, 0.40, 0.64),
                bloom_inner=(0.42, 0.56, 0.68),
                bloom_center=(0.64, 0.54, 0.18),
                n_petals=6,
                flower_style="bell",
            )

    # --------------------------------------------------------------------------
    # Organic BMesh Helpers
    # --------------------------------------------------------------------------

    def _add_branch(
        bm: bmesh.types.BMesh,
        pts: list[Vector],
        radii: list[float],
        segs: int = 8,
        flute_amp: float = 0.0,
        flute_freq: int = 5,
        twist_rate: float = 0.16,
        cap_start: bool = True,
        cap_end: bool = True,
        base_flare: float = 0.0,
        elliptic_z: float = 1.0,
    ) -> None:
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
            flute_fade = max(0.0, 1.0 - frac * 1.12)
            # Smooth exponential basal root-skirt flare built directly into trunk geometry!
            flare_f = 1.0 + base_flare * math.exp(-((frac / 0.24) ** 1.6))
            for s in range(segs):
                ang = (s / segs) * math.tau
                lobe = flute_amp * flute_fade * (
                    0.75 * math.cos(ang * flute_freq + idx * twist_rate)
                    + 0.25 * math.cos(ang * (flute_freq * 2) - idx * twist_rate * 0.7)
                )
                r_eff = rad * flare_f * (1.0 + lobe)
                offset = u_vec * (math.cos(ang) * r_eff) + v_vec * (math.sin(ang) * r_eff * elliptic_z)
                ring.append(sub.verts.new(p + offset))
            rings.append(ring)

        for k in range(len(rings) - 1):
            v0_uv = cum_len[k] * 0.36
            v1_uv = cum_len[k + 1] * 0.36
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
                a0, a1 = (ns / segs) * math.tau, (s / segs) * math.tau
                for lp, uv in zip(
                    f.loops,
                    ((0.5 + 0.4 * math.cos(a0), 0.5 + 0.4 * math.sin(a0)),
                     (0.5 + 0.4 * math.cos(a1), 0.5 + 0.4 * math.sin(a1)),
                     (0.5, 0.5)),
                ):
                    lp[uv_layer].uv = uv
        if cap_end:
            vc = sub.verts.new(pts[-1])
            for s in range(segs):
                ns = (s + 1) % segs
                f = sub.faces.new((rings[-1][s], rings[-1][ns], vc))
                a0, a1 = (s / segs) * math.tau, (ns / segs) * math.tau
                for lp, uv in zip(
                    f.loops,
                    ((0.5 + 0.4 * math.cos(a0), 0.5 + 0.4 * math.sin(a0)),
                     (0.5 + 0.4 * math.cos(a1), 0.5 + 0.4 * math.sin(a1)),
                     (0.5, 0.5)),
                ):
                    lp[uv_layer].uv = uv

        bmesh.ops.recalc_face_normals(sub, faces=sub.faces)
        ensure_positive_uvs(sub)
        _merge_sub(bm, sub, recalc=False)

    def _add_organic_root(
        bm: bmesh.types.BMesh,
        trunk_base: Vector,
        ang_rad: float,
        reach: float,
        z_bottom: float,
        r_shoulder: float,
        rng: random.Random,
    ) -> None:
        """
        Sculpts a 7-station sinuous, undulating creeping buttress root with a wide rounded shoulder
        blending smoothly out of the flared trunk base, organic ground-hugging root knuckles, and
        gentle lateral meander before plunging underground (ZERO rigid shark-fin spikes!).
        """
        rdir = Vector((math.cos(ang_rad), math.sin(ang_rad), 0.0))
        perp = Vector((-rdir.y, rdir.x, 0.0))
        sw1 = rng.uniform(-0.18, 0.18) * reach
        sw2 = sw1 * 0.65 + rng.uniform(-0.16, 0.16) * reach
        pts = [
            trunk_base + Vector((0.0, 0.0, 0.92)) + rdir * 0.04,
            trunk_base + Vector((0.0, 0.0, 0.54)) + rdir * (reach * 0.18) + perp * (sw1 * 0.20),
            trunk_base + Vector((0.0, 0.0, 0.24)) + rdir * (reach * 0.38) + perp * (sw1 * 0.55),
            trunk_base + Vector((0.0, 0.0, 0.12)) + rdir * (reach * 0.58) + perp * sw1,
            trunk_base + Vector((0.0, 0.0, 0.05)) + rdir * (reach * 0.76) + perp * sw2,
            trunk_base + Vector((0.0, 0.0, -0.10)) + rdir * (reach * 0.90) + perp * (sw2 * 1.10),
            trunk_base + Vector((0.0, 0.0, z_bottom)) + rdir * reach + perp * (sw2 * 1.15),
        ]
        rads = [
            r_shoulder * 1.25,
            r_shoulder * 1.02,
            r_shoulder * 0.78,
            r_shoulder * 0.60,
            r_shoulder * 0.44,
            r_shoulder * 0.28,
            max(0.032, r_shoulder * 0.14),
        ]
        _add_branch(bm, pts, rads, segs=10, flute_amp=0.10, flute_freq=3, twist_rate=0.12)

    def _add_collared_limb(
        bm: bmesh.types.BMesh,
        p0: Vector,
        p1: Vector,
        p2: Vector,
        p3: Vector,
        r_start: float,
        r_end: float = 0.034,
        segs: int = 9,
    ) -> None:
        """
        Sweeps a 6-station curved primary limb with an organic flared wood collar (`1.46x -> 1.14x`)
        blending smoothly out of the trunk instead of an abrupt stick-in-cylinder crease!
        """
        d0 = (p1 - p0).normalized()
        # Start slightly recessed inside trunk core with flared branch collar shoulder
        p_in = p0 - d0 * (r_start * 0.55)
        p_col = p0.lerp(p1, 0.24)
        p_mid = p1.lerp(p2, 0.50)
        pts = [p_in, p_col, p1, p_mid, p2, p3]
        rads = [
            r_start * 1.46,
            r_start * 1.14,
            r_start * 0.86,
            r_start * 0.64,
            r_start * 0.44,
            r_end,
        ]
        _add_branch(bm, pts, rads, segs=segs, flute_amp=0.06, flute_freq=4, twist_rate=0.15)

    def _add_spray_whorl(
        bm_deep: bmesh.types.BMesh,
        bm_sun: bmesh.types.BMesh,
        anchor: Vector,
        out_dir: Vector,
        rng: random.Random,
        n_cards: int = 6,
        card_len: float = 1.65,
        card_w: float = 1.38,
        arch_up: float = 0.22,
        droop_tip: float = 0.34,
        elev_lo: float = -0.18,
        elev_hi: float = 0.34,
        sun_ratio: float = 0.52,
        wind_bias: Vector | None = None,
    ) -> None:
        out_h = Vector((out_dir.x, out_dir.y, 0.0))
        if out_h.length < 1e-4:
            out_h = Vector((1.0, 0.0, 0.0))
        out_h.normalize()

        for i in range(n_cards):
            az = (i / n_cards) * math.tau + rng.uniform(-0.26, 0.26)
            radial = Vector((math.cos(az), math.sin(az), 0.0))
            horiz = radial * 0.72 + out_h * 0.32
            if wind_bias is not None:
                horiz = horiz + wind_bias
            horiz.normalize()
            elev = rng.uniform(elev_lo, elev_hi)
            b_dir = (horiz + Vector((0.0, 0.0, elev))).normalized()
            jitter = Vector((rng.uniform(-0.14, 0.14), rng.uniform(-0.14, 0.14), rng.uniform(-0.10, 0.10)))
            cl = card_len * rng.uniform(0.84, 1.18)
            cw = card_w * rng.uniform(0.84, 1.15)
            roll = rng.uniform(-44.0, 44.0)
            is_sun = (elev > 0.05 and rng.random() < sun_ratio + 0.18) or (rng.random() < sun_ratio * 0.55)
            tgt = bm_sun if is_sun else bm_deep
            add_curved_foliage_card(
                tgt,
                origin=anchor + jitter,
                direction=b_dir,
                up_hint=Vector((0.0, 0.0, 1.0)),
                length=cl,
                width=cw,
                arch_up=arch_up * rng.uniform(0.85, 1.20),
                droop_tip=droop_tip * rng.uniform(0.80, 1.25),
                camber=0.17,
                roll_deg=roll,
                segs_v=3,
                segs_u=2,
            )

    def _add_humus_mound(
        bm: bmesh.types.BMesh,
        center: Vector,
        rx: float,
        ry: float,
        height: float,
        z_base: float,
        seed: int,
    ) -> None:
        """Closed-manifold irregular mossy soil mound anchoring undergrowth ferns/wildflowers cleanly."""
        sub = bmesh.new()
        uv_layer = sub.loops.layers.uv.verify()
        rng = random.Random(seed)
        segs = 12
        rings_r = [1.0, 0.68, 0.34]
        rings_z = [z_base, z_base + height * 0.58, z_base + height * 0.94]
        ring_v: list[list[bmesh.types.BMVert]] = []
        for rk, (rf, rz) in enumerate(zip(rings_r, rings_z)):
            row = []
            for s in range(segs):
                a = (s / segs) * math.tau
                wob = 1.0 + 0.12 * math.sin(a * 3.0 + seed) + 0.08 * math.cos(a * 5.0 - seed * 0.5)
                x = center.x + math.cos(a) * rx * rf * wob
                y = center.y + math.sin(a) * ry * rf * wob
                z = rz + (rng.uniform(-0.015, 0.015) if rk > 0 else 0.0)
                row.append(sub.verts.new(Vector((x, y, z))))
            ring_v.append(row)

        v_top = sub.verts.new(Vector((center.x, center.y, z_base + height)))
        v_bot = sub.verts.new(Vector((center.x, center.y, z_base)))

        for rk in range(len(ring_v) - 1):
            for s in range(segs):
                ns = (s + 1) % segs
                f = sub.faces.new((ring_v[rk][s], ring_v[rk][ns], ring_v[rk + 1][ns], ring_v[rk + 1][s]))
                for lp in f.loops:
                    co = lp.vert.co - center
                    lp[uv_layer].uv = (0.5 + co.x / (rx * 2.2), 0.5 + co.y / (ry * 2.2))

        for s in range(segs):
            ns = (s + 1) % segs
            ft = sub.faces.new((ring_v[-1][s], ring_v[-1][ns], v_top))
            for lp in ft.loops:
                co = lp.vert.co - center
                lp[uv_layer].uv = (0.5 + co.x / (rx * 2.2), 0.5 + co.y / (ry * 2.2))
            fb = sub.faces.new((ring_v[0][ns], ring_v[0][s], v_bot))
            for lp in fb.loops:
                co = lp.vert.co - center
                lp[uv_layer].uv = (0.5 + co.x / (rx * 2.2), 0.5 + co.y / (ry * 2.2))

        bmesh.ops.recalc_face_normals(sub, faces=sub.faces)
        ensure_positive_uvs(sub)
        _merge_sub(bm, sub, recalc=False)

    # --------------------------------------------------------------------------
    # 1. pr_tel_surf_tree_01.glb -- Windswept Coastal Canopy Ithorian Tree (~7.4 m)
    # --------------------------------------------------------------------------
    def build_tree_01(cache: SurfaceFloraMaterialCache) -> list[bpy.types.Object]:
        rng = random.Random(231001)
        bm_bark = bmesh.new()
        bm_deep = bmesh.new()
        bm_sun = bmesh.new()

        # Wind-sculpted gracefully leaning fluted trunk (`segs=18` + continuous root-skirt flare!)
        wind_v = Vector((0.32, 0.16, 0.0))
        trunk_pts = [
            Vector((0.00, 0.00, -0.32)),
            Vector((0.01, 0.01, 0.10)),
            Vector((0.04, 0.02, 0.58)),
            Vector((0.11, 0.05, 1.15)),
            Vector((0.20, 0.09, 1.80)),
            Vector((0.32, 0.15, 2.50)),
            Vector((0.44, 0.21, 3.35)),
            Vector((0.55, 0.27, 4.25)),
            Vector((0.66, 0.33, 5.15)),
            Vector((0.76, 0.38, 5.88)),
        ]
        trunk_rad = [0.68, 0.56, 0.46, 0.41, 0.37, 0.33, 0.27, 0.21, 0.15, 0.09]
        _add_branch(bm_bark, trunk_pts, trunk_rad, segs=18, flute_amp=0.22, flute_freq=6, base_flare=0.42)

        # 6 smooth undulating creeping surface roots emerging directly out of the flared trunk lobes!
        for ri in range(6):
            ang = (ri / 6.0) * math.tau + rng.uniform(-0.14, 0.14)
            rdir = Vector((math.cos(ang), math.sin(ang), 0.0))
            wind_brace = 1.22 if rdir.dot(wind_v.normalized()) < -0.1 else 0.96
            reach = rng.uniform(1.18, 1.56) * wind_brace
            _add_organic_root(bm_bark, Vector((0.0, 0.0, 0.0)), ang, reach, -0.32, r_shoulder=0.26, rng=rng)

        # 8 sweeping asymmetrical wind-sculpted primary boughs with organic flared branch collars!
        limb_specs = [
            # (az_deg, start_z, reach, end_z, droop)
            (  10.0, 3.05, 3.15, 4.65, 0.28),
            (  56.0, 3.30, 2.95, 5.10, 0.22),
            ( 116.0, 3.20, 2.35, 4.90, 0.20),
            ( 182.0, 3.15, 1.95, 4.70, 0.16),  # Shorter windward limb!
            ( 244.0, 3.25, 2.30, 4.95, 0.20),
            ( 308.0, 2.98, 2.95, 4.55, 0.28),
            (  26.0, 4.35, 2.10, 6.45, 0.12),  # Sweeping leeward upper-crown billow!
            ( 210.0, 4.50, 1.45, 6.15, 0.10),  # Secondary windward crown crest
        ]
        spray_nodes: list[tuple[Vector, Vector, float, bool]] = []

        for idx, (az_deg, sz, reach, ez, droop_t) in enumerate(limb_specs):
            az = math.radians(az_deg + rng.uniform(-8.0, 8.0))
            d = Vector((math.cos(az), math.sin(az), 0.0))
            perp = Vector((-d.y, d.x, 0.0))
            t_tr = max(0.0, min(1.0, (sz + 0.32) / 6.20))
            p0 = Vector((0.76 * t_tr, 0.38 * t_tr, sz))
            p1 = p0 + d * (reach * 0.36) + perp * rng.uniform(-0.22, 0.22) + Vector((0.0, 0.0, (ez - sz) * 0.48))
            p2 = p0 + d * (reach * 0.74) + perp * rng.uniform(-0.24, 0.24) + Vector((0.0, 0.0, (ez - sz) * 0.90))
            p3 = p0 + d * reach + wind_v * 0.48 + Vector((0.0, 0.0, ez - sz - droop_t))
            r_start = 0.20 if idx < 6 else 0.14
            _add_collared_limb(bm_bark, p0, p1, p2, p3, r_start=r_start, r_end=0.036, segs=9)
            spray_nodes.append((p3, d, 1.06, idx >= 6))
            spray_nodes.append((p2 + Vector((0.0, 0.0, 0.18)), d, 0.96, idx >= 6))

            for si in range(3):
                base_p = p1.lerp(p2, 0.46) if si == 0 else p2.lerp(p3, 0.34 + 0.32 * (si - 1))
                side_ang = az + (0.66 if si % 2 == 0 else -0.66) + rng.uniform(-0.18, 0.18)
                sd = Vector((math.cos(side_ang), math.sin(side_ang), 0.0))
                s_reach = rng.uniform(0.85, 1.38)
                dz = rng.uniform(0.32, 0.84)
                q1 = base_p + sd * (s_reach * 0.55) + Vector((0.0, 0.0, dz * 0.65))
                q2 = base_p + sd * s_reach + wind_v * 0.35 + Vector((0.0, 0.0, dz))
                _add_branch(bm_bark, [base_p, q1, q2], [0.085, 0.055, 0.024], segs=6)
                spray_nodes.append((q2, sd, 0.98, q2.z > 5.4))

        # Sculpted billowing asymmetric coastal dome crown (rich vertical volume up to ~7.8 m!)
        for ci in range(6):
            ca = (ci / 6.0) * math.tau + 0.25
            h_billow = 5.95 + (0.55 if math.cos(ca - 0.4) > 0.0 else 0.05) + (ci % 2) * 0.28
            spray_nodes.append((
                Vector((0.80 + math.cos(ca) * 1.48, 0.38 + math.sin(ca) * 1.36, h_billow)),
                Vector((math.cos(ca), math.sin(ca), 0.0)),
                1.06,
                True,
            ))
        spray_nodes.append((Vector((0.95, 0.45, 6.85)), Vector((0.8, 0.4, 0.0)), 1.12, True))
        spray_nodes.append((Vector((0.35, 0.12, 6.45)), Vector((-0.4, -0.2, 0.0)), 1.00, True))

        for pos, odir, sc, is_crown in spray_nodes:
            _add_spray_whorl(
                bm_deep, bm_sun,
                anchor=pos, out_dir=odir, rng=rng,
                n_cards=6,
                card_len=1.58 * sc,
                card_w=1.34 * sc,
                arch_up=0.24 if is_crown else 0.18,
                droop_tip=0.26 if is_crown else 0.38,
                elev_lo=-0.08 if is_crown else -0.22,
                elev_hi=0.34 if is_crown else 0.26,
                sun_ratio=0.66 if is_crown else 0.48,
                wind_bias=wind_v,
            )

        return [
            o for o in [
                make_mesh_obj("tel_surf_tree01_bark", bm_bark, cache.get("bark_coast"), smooth=True, recalc=True),
                make_mesh_obj("tel_surf_tree01_leaf_deep", bm_deep, cache.get("leaf_coast_deep"), smooth=True, recalc=False),
                make_mesh_obj("tel_surf_tree01_leaf_sun", bm_sun, cache.get("leaf_coast_sun"), smooth=True, recalc=False),
            ] if o is not None
        ]

    # --------------------------------------------------------------------------
    # 2. pr_tel_surf_tree_02.glb -- Tall Terraced Ithorian Grove Tree (~9.6 m)
    # --------------------------------------------------------------------------
    def build_tree_02(cache: SurfaceFloraMaterialCache) -> list[bpy.types.Object]:
        rng = random.Random(231002)
        bm_bark = bmesh.new()
        bm_deep = bmesh.new()
        bm_crown = bmesh.new()

        # Tall cathedral-noble sinuous fluted Ithorian Bafforr trunk (`segs=18` + organic flared root skirt!)
        trunk_pts = [
            Vector((0.00, 0.00, -0.32)),
            Vector((0.01, -0.01, 0.18)),
            Vector((0.04, -0.02, 0.85)),
            Vector((0.11, -0.06, 1.75)),
            Vector((0.12, -0.07, 2.75)),
            Vector((0.05, -0.02, 3.85)),
            Vector((-0.06, 0.05, 5.15)),
            Vector((-0.08, 0.06, 6.40)),
            Vector((-0.02, 0.02, 7.60)),
            Vector((0.04, -0.02, 8.68)),
        ]
        trunk_rad = [0.74, 0.60, 0.50, 0.44, 0.40, 0.35, 0.29, 0.22, 0.15, 0.08]
        _add_branch(bm_bark, trunk_pts, trunk_rad, segs=18, flute_amp=0.22, flute_freq=7, base_flare=0.44)

        # 7 undulating creeping buttress roots emerging smoothly out of the flared Bafforr root skirt
        for ri in range(7):
            ang = (ri / 7.0) * math.tau + rng.uniform(-0.14, 0.14)
            reach = rng.uniform(1.22, 1.62)
            _add_organic_root(bm_bark, Vector((0.0, 0.0, 0.0)), ang, reach, -0.32, r_shoulder=0.27, rng=rng)

        # Organic asymmetrical terraced Bafforr canopy (staggered heights + bridging mid-boughs + vaulted crown dome!)
        limb_defs = [
            # Lower asymmetrical sweeping boughs (staggered Z = 2.85..3.70, NOT a uniform flat ring!)
            (Vector((0.08, -0.04, 2.85)),  22.0, 2.85, 0.75, 0.18, 1.06, 0),
            (Vector((0.07, -0.03, 3.15)),  96.0, 2.45, 0.90, 0.17, 1.02, 0),
            (Vector((0.06, -0.03, 3.50)), 168.0, 2.95, 0.85, 0.18, 1.06, 0),
            (Vector((0.07, -0.03, 2.98)), 245.0, 2.30, 0.80, 0.16, 1.00, 0),
            (Vector((0.06, -0.03, 3.42)), 312.0, 2.70, 1.00, 0.17, 1.04, 0),
            # Organic diagonal bridging boughs breaking the middle gap naturally
            (Vector((-0.02, 0.02, 4.35)),  58.0, 2.25, 1.15, 0.14, 0.98, 1),
            (Vector((-0.04, 0.04, 4.65)), 212.0, 2.35, 1.10, 0.14, 0.98, 1),
            # Middle sculptural terraced boughs (staggered Z = 5.15..5.95)
            (Vector((-0.08, 0.06, 5.15)), 125.0, 2.55, 0.95, 0.14, 1.02, 1),
            (Vector((-0.08, 0.06, 5.45)), 280.0, 2.45, 0.90, 0.14, 1.00, 1),
            (Vector((-0.07, 0.05, 5.75)),  14.0, 2.20, 1.05, 0.13, 0.98, 1),
            (Vector((-0.06, 0.05, 5.85)), 188.0, 2.10, 1.00, 0.13, 0.96, 1),
            # Upper vaulted crown spire boughs (staggered Z = 6.95..7.95, rising cleanly to dome!)
            (Vector((-0.03, 0.03, 6.95)),  68.0, 1.85, 1.05, 0.11, 0.96, 2),
            (Vector((-0.02, 0.02, 7.25)), 156.0, 1.75, 1.15, 0.11, 0.96, 2),
            (Vector((-0.01, 0.01, 7.45)), 252.0, 1.80, 1.10, 0.10, 0.94, 2),
            (Vector((0.01, 0.00, 7.75)),  342.0, 1.55, 1.15, 0.10, 0.94, 2),
        ]
        spray_nodes: list[tuple[Vector, Vector, float, int]] = []

        for p0, az_deg, reach, dz, r_base, c_sc, t_idx in limb_defs:
            az = math.radians(az_deg + rng.uniform(-9.0, 9.0))
            d = Vector((math.cos(az), math.sin(az), 0.0))
            perp = Vector((-d.y, d.x, 0.0))
            p1 = p0 + d * (reach * 0.38) + perp * rng.uniform(-0.20, 0.20) + Vector((0.0, 0.0, dz * 0.56))
            p2 = p0 + d * (reach * 0.76) + perp * rng.uniform(-0.22, 0.22) + Vector((0.0, 0.0, dz * 1.00))
            p3 = p0 + d * reach + Vector((0.0, 0.0, dz * 0.88))
            _add_collared_limb(bm_bark, p0, p1, p2, p3, r_start=r_base, r_end=0.034, segs=8)
            spray_nodes.append((p3, d, c_sc, t_idx))
            spray_nodes.append((p2 + Vector((0.0, 0.0, 0.12)), d, c_sc * 0.90, t_idx))

            for sgn in (-1.0, 1.0):
                ang2 = az + sgn * 0.62 + rng.uniform(-0.14, 0.14)
                d2 = Vector((math.cos(ang2), math.sin(ang2), 0.0))
                q0 = p1.lerp(p2, 0.52)
                sr = reach * rng.uniform(0.38, 0.52)
                q1 = q0 + d2 * (sr * 0.55) + Vector((0.0, 0.0, 0.18))
                q2 = q0 + d2 * sr + Vector((0.0, 0.0, 0.28))
                _add_branch(bm_bark, [q0, q1, q2], [r_base * 0.48, r_base * 0.30, 0.022], segs=6)
                spray_nodes.append((q2, d2, c_sc * 0.88, t_idx))

        # Sculpted vaulted crowning apex dome (rounded organic peak to ~9.8 m, never flat-topped!)
        spray_nodes.append((Vector((0.04, -0.02, 8.95)), Vector((0.0, 1.0, 0.0)), 1.06, 2))
        for ci in range(5):
            ca = (ci / 5.0) * math.tau + 0.35
            spray_nodes.append((
                Vector((math.cos(ca) * 0.92, math.sin(ca) * 0.92, 8.35 + (ci % 2) * 0.30)),
                Vector((math.cos(ca), math.sin(ca), 0.0)),
                0.96,
                2,
            ))

        for pos, odir, sc, t_idx in spray_nodes:
            _add_spray_whorl(
                bm_deep, bm_crown,
                anchor=pos, out_dir=odir, rng=rng,
                n_cards=5 if t_idx < 2 else 6,
                card_len=1.50 * sc,
                card_w=1.28 * sc,
                arch_up=0.18 if t_idx < 2 else 0.24,
                droop_tip=0.34 if t_idx < 2 else 0.26,  # Graceful horizontal weeping terrace pads!
                elev_lo=-0.16 if t_idx < 2 else -0.04,
                elev_hi=0.22 if t_idx < 2 else 0.34,
                sun_ratio=0.38 if t_idx == 0 else (0.56 if t_idx == 1 else 0.74),
            )

        return [
            o for o in [
                make_mesh_obj("tel_surf_tree02_bark", bm_bark, cache.get("bark_grove"), smooth=True, recalc=True),
                make_mesh_obj("tel_surf_tree02_leaf_deep", bm_deep, cache.get("leaf_grove_deep"), smooth=True, recalc=False),
                make_mesh_obj("tel_surf_tree02_leaf_crown", bm_crown, cache.get("leaf_grove_crown"), smooth=True, recalc=False),
            ] if o is not None
        ]

    # --------------------------------------------------------------------------
    # 3. pr_tel_surf_tree_03.glb -- Gnarled Bluff-Edge Coastal Cypress / Banyan (~5.8 m)
    # --------------------------------------------------------------------------
    def build_tree_03(cache: SurfaceFloraMaterialCache) -> list[bpy.types.Object]:
        rng = random.Random(231003)
        bm_bark = bmesh.new()
        bm_deep = bmesh.new()
        bm_sun = bmesh.new()

        # Dramatic gnarled, twisted twin-leader bluff-edge trunk (`segs=18` + continuous flared banyan base!)
        leader_a = [
            Vector((0.00, 0.00, -0.38)),
            Vector((-0.05, 0.04, 0.08)),
            Vector((-0.14, 0.12, 0.62)),
            Vector((-0.30, 0.22, 1.25)),
            Vector((-0.26, 0.20, 1.90)),
            Vector((-0.08, 0.08, 2.55)),
            Vector((0.18, -0.08, 3.25)),
            Vector((0.46, -0.22, 4.18)),
        ]
        _add_branch(
            bm_bark, leader_a,
            [0.64, 0.54, 0.44, 0.36, 0.31, 0.26, 0.20, 0.11],
            segs=18, flute_amp=0.22, flute_freq=6, twist_rate=0.26, base_flare=0.45,
        )

        # Secondary gnarled twisting twin trunk emerging with a smooth organic collar from lower bole!
        leader_b = [
            Vector((-0.06, 0.05, 0.36)),
            Vector((0.12, -0.08, 0.78)),
            Vector((0.44, -0.30, 1.38)),
            Vector((0.92, -0.52, 2.02)),
            Vector((1.48, -0.68, 2.74)),
            Vector((1.95, -0.78, 3.26)),
        ]
        _add_branch(
            bm_bark, leader_b,
            [0.36, 0.28, 0.22, 0.17, 0.11, 0.052],
            segs=12, flute_amp=0.14, flute_freq=4, twist_rate=0.24,
        )

        # Dramatic weathered bare wind-carved deadwood snag spur with flared junction collar
        snag_pts = [
            Vector((-0.20, 0.16, 1.56)),
            Vector((-0.44, 0.30, 1.82)),
            Vector((-0.86, 0.54, 2.18)),
            Vector((-1.32, 0.78, 2.48)),
            Vector((-1.58, 0.90, 2.62)),
        ]
        _add_branch(bm_bark, snag_pts, [0.16, 0.11, 0.075, 0.042, 0.015], segs=7)

        # 7 undulating cliff-clinging banyan surface roots plunging deep to Z = -0.38 m (ZERO spiky cones!)
        for ri in range(7):
            ang = (ri / 7.0) * math.tau + rng.uniform(-0.16, 0.16)
            reach = rng.uniform(1.26, 1.78)
            _add_organic_root(bm_bark, Vector((-0.02, 0.02, 0.0)), ang, reach, -0.38, r_shoulder=0.26, rng=rng)

        # Sweeping horizontal sculpted cypress-pad boughs from both gnarled leaders
        bough_specs = [
            (Vector((-0.20, 0.16, 2.20)), 145.0, 2.15, 3.05, 0.16),
            (Vector((-0.10, 0.10, 2.55)), 228.0, 2.05, 3.35, 0.15),
            (Vector((0.12, -0.04, 3.05)),  55.0, 2.10, 3.92, 0.14),
            (Vector((0.26, -0.12, 3.45)), 185.0, 1.85, 4.35, 0.13),
            (Vector((0.40, -0.18, 3.95)), 315.0, 1.75, 4.65, 0.12),
            (Vector((0.46, -0.22, 4.18)),  95.0, 1.45, 4.88, 0.10),
            # Off twin reaching bluff-overhang leader_b
            (Vector((1.12, -0.58, 2.25)), 290.0, 1.55, 2.88, 0.12),
            (Vector((1.48, -0.68, 2.74)),  10.0, 1.50, 3.38, 0.11),
            (Vector((1.95, -0.78, 3.26)), 340.0, 1.20, 3.72, 0.09),
        ]
        spray_nodes: list[tuple[Vector, Vector, float, bool]] = [
            (Vector((0.46, -0.22, 4.55)), Vector((0.3, -0.2, 0.0)), 1.06, True),
            (Vector((1.95, -0.78, 3.42)), Vector((0.9, -0.3, 0.0)), 1.02, True),
        ]

        for p0, az_deg, reach, ez, r_st in bough_specs:
            az = math.radians(az_deg + rng.uniform(-10.0, 10.0))
            d = Vector((math.cos(az), math.sin(az), 0.0))
            perp = Vector((-d.y, d.x, 0.0))
            p1 = p0 + d * (reach * 0.45) + perp * rng.uniform(-0.22, 0.22) + Vector((0.0, 0.0, (ez - p0.z) * 0.48))
            p2 = p0 + d * reach + Vector((0.0, 0.0, ez - p0.z))
            p_mid = p1.lerp(p2, 0.52)
            _add_collared_limb(bm_bark, p0, p1, p_mid, p2, r_start=r_st, r_end=0.032, segs=8)
            spray_nodes.append((p2, d, 0.98, ez > 3.8))

            for sgn in (-1.0, 1.0):
                ang2 = az + sgn * 0.72 + rng.uniform(-0.15, 0.15)
                d2 = Vector((math.cos(ang2), math.sin(ang2), 0.0))
                q0 = p1.lerp(p2, 0.50)
                q1 = q0 + d2 * rng.uniform(0.65, 1.05) + Vector((0.0, 0.0, rng.uniform(0.08, 0.30)))
                _add_branch(bm_bark, [q0, q1], [r_st * 0.46, 0.022], segs=6)
                spray_nodes.append((q1, d2, 0.90, ez > 3.8))

        for pos, odir, sc, is_upper in spray_nodes:
            _add_spray_whorl(
                bm_deep, bm_sun,
                anchor=pos, out_dir=odir, rng=rng,
                n_cards=6,
                card_len=1.42 * sc,
                card_w=1.24 * sc,
                arch_up=0.14,
                droop_tip=0.22,  # Sculpted flat-topped windswept Monterey-cypress pads!
                elev_lo=-0.10,
                elev_hi=0.22,
                sun_ratio=0.62 if is_upper else 0.40,
                wind_bias=Vector((0.28, -0.12, 0.0)),
            )

        return [
            o for o in [
                make_mesh_obj("tel_surf_tree03_bark", bm_bark, cache.get("bark_cypress"), smooth=True, recalc=True),
                make_mesh_obj("tel_surf_tree03_leaf_deep", bm_deep, cache.get("leaf_cypress_deep"), smooth=True, recalc=False),
                make_mesh_obj("tel_surf_tree03_leaf_sun", bm_sun, cache.get("leaf_cypress_sun"), smooth=True, recalc=False),
            ] if o is not None
        ]

    # --------------------------------------------------------------------------
    # 4. pr_tel_surf_fern_01.glb -- Lush Coastal Sword-Fern Undergrowth Cluster
    # --------------------------------------------------------------------------
    def build_fern_01(cache: SurfaceFloraMaterialCache) -> list[bpy.types.Object]:
        rng = random.Random(231004)
        bm_humus = bmesh.new()
        bm_fiddle = bmesh.new()
        bm_mature = bmesh.new()
        bm_young = bmesh.new()

        # Fuller organic mossy rhizome crown (z = -0.08 .. +0.09) so every frond stipe embeds SOLIDLY with ZERO air gap!
        _add_humus_mound(bm_humus, Vector((0.0, 0.0, 0.0)), 0.34, 0.32, 0.17, z_base=-0.08, seed=2340)
        _add_humus_mound(bm_humus, Vector((0.24, 0.16, 0.0)), 0.19, 0.18, 0.12, z_base=-0.08, seed=2341)
        _add_humus_mound(bm_humus, Vector((-0.22, 0.18, 0.0)), 0.18, 0.17, 0.11, z_base=-0.08, seed=2342)

        # 5 sculpted 3D curled emerging fern fiddlehead crosiers spiraling organically out of the crown center!
        for fi in range(5):
            az = (fi / 5.0) * math.tau + 0.42
            hd = Vector((math.cos(az), math.sin(az), 0.0))
            sh = rng.uniform(0.24, 0.34)
            curl_r = rng.uniform(0.032, 0.044)
            f_pts = [
                hd * 0.02 + Vector((0.0, 0.0, -0.02)),
                hd * 0.045 + Vector((0.0, 0.0, sh * 0.45)),
                hd * 0.065 + Vector((0.0, 0.0, sh * 0.85)),
                hd * (0.065 + curl_r * 0.85) + Vector((0.0, 0.0, sh + curl_r * 0.55)),
                hd * (0.065 + curl_r * 1.15) + Vector((0.0, 0.0, sh - curl_r * 0.15)),
                hd * (0.065 + curl_r * 0.45) + Vector((0.0, 0.0, sh - curl_r * 0.45)),
                hd * (0.065 + curl_r * 0.25) + Vector((0.0, 0.0, sh + curl_r * 0.05)),
            ]
            f_rads = [0.022, 0.018, 0.015, 0.014, 0.012, 0.010, 0.007]
            _add_branch(bm_fiddle, f_pts, f_rads, segs=6)

        # Main central upright emerging sunlit young fronds anchored DEEP inside the crown (`z = -0.02`)!
        for ci in range(7):
            az = (ci / 7.0) * math.tau + rng.uniform(-0.18, 0.18)
            horiz = Vector((math.cos(az), math.sin(az), 0.0))
            fdir = (horiz * 0.60 + Vector((0.0, 0.0, rng.uniform(1.12, 1.48)))).normalized()
            orig = horiz * rng.uniform(0.00, 0.03) + Vector((0.0, 0.0, -0.02))
            flen = rng.uniform(0.84, 1.06)
            add_curved_foliage_card(
                bm_young,
                origin=orig,
                direction=fdir,
                up_hint=Vector((0.0, 0.0, 1.0)),
                length=flen,
                width=flen * rng.uniform(0.40, 0.48),
                arch_up=0.22,
                droop_tip=0.28,
                camber=0.16,
                roll_deg=rng.uniform(-14.0, 14.0),
                segs_v=4,
                segs_u=2,
            )

        # Low hugging basal skirt fronds draping directly over the mossy crown lip (eliminates all macro air gaps!)
        for bi in range(8):
            az = (bi / 8.0) * math.tau + 0.20 + rng.uniform(-0.16, 0.16)
            horiz = Vector((math.cos(az), math.sin(az), 0.0))
            fdir = (horiz + Vector((0.0, 0.0, rng.uniform(0.16, 0.34)))).normalized()
            orig = horiz * rng.uniform(0.00, 0.04) + Vector((0.0, 0.0, -0.02))
            flen = rng.uniform(0.76, 0.98)
            add_curved_foliage_card(
                bm_mature,
                origin=orig,
                direction=fdir,
                up_hint=Vector((0.0, 0.0, 1.0)),
                length=flen,
                width=flen * rng.uniform(0.44, 0.52),
                arch_up=0.16,
                droop_tip=0.38,
                camber=0.18,
                roll_deg=rng.uniform(-14.0, 14.0),
                segs_v=4,
                segs_u=2,
            )

        # Mid & outer sweeping arched mature fronds rooted solidly into central + companion rhizome crowns
        rosettes = [
            (Vector((0.00, 0.00, -0.02)), 10, 1.02),
            (Vector((0.24, 0.16, -0.02)),  5, 0.74),
            (Vector((-0.22, 0.18, -0.02)), 4, 0.70),
        ]
        for r_idx, (ctr, n_fronds, sc) in enumerate(rosettes):
            for fi in range(n_fronds):
                is_mid = (fi % 2 == 0)
                az = (fi / n_fronds) * math.tau + rng.uniform(-0.18, 0.18) + r_idx * 0.85
                horiz = Vector((math.cos(az), math.sin(az), 0.0))
                elev = rng.uniform(0.70, 0.98) if is_mid else rng.uniform(0.34, 0.58)
                fdir = (horiz + Vector((0.0, 0.0, elev))).normalized()
                orig = ctr + horiz * rng.uniform(0.00, 0.04)
                flen = (rng.uniform(0.84, 1.06) if is_mid else rng.uniform(0.92, 1.16)) * sc
                fw = flen * rng.uniform(0.42, 0.50)
                tgt = bm_young if (r_idx > 0 and fi % 3 == 0) else bm_mature
                add_curved_foliage_card(
                    tgt,
                    origin=orig,
                    direction=fdir,
                    up_hint=Vector((0.0, 0.0, 1.0)),
                    length=flen,
                    width=fw,
                    arch_up=0.24 if is_mid else 0.20,
                    droop_tip=0.34 if is_mid else 0.44,
                    camber=0.16,
                    roll_deg=rng.uniform(-16.0, 16.0),
                    segs_v=4,
                    segs_u=2,
                )

        return [
            o for o in [
                make_mesh_obj("tel_surf_fern01_humus", bm_humus, cache.get("humus_moss"), smooth=True, recalc=True),
                make_mesh_obj("tel_surf_fern01_fiddleheads", bm_fiddle, cache.get("fiddlehead_green"), smooth=True, recalc=True),
                make_mesh_obj("tel_surf_fern01_mature", bm_mature, cache.get("fern_mature"), smooth=True, recalc=False),
                make_mesh_obj("tel_surf_fern01_young", bm_young, cache.get("fern_young"), smooth=True, recalc=False),
            ] if o is not None
        ]

    # --------------------------------------------------------------------------
    # 5. pr_tel_surf_wildflower_01.glb -- Sunlit Coastal Wildflower & Sedge Clump
    # --------------------------------------------------------------------------
    def build_wildflower_01(cache: SurfaceFloraMaterialCache) -> list[bpy.types.Object]:
        rng = random.Random(231005)
        bm_humus = bmesh.new()
        bm_sedge = bmesh.new()
        bm_gold = bmesh.new()
        bm_azure = bmesh.new()

        _add_humus_mound(bm_humus, Vector((0.0, 0.0, 0.0)), 0.30, 0.28, 0.075, z_base=-0.06, seed=2350)

        # Inner lush core sedge shoots filling the rosette center 100% (ZERO hollow overhead donut!)
        for i in range(6):
            az = (i / 6.0) * math.tau + rng.uniform(-0.20, 0.20)
            horiz = Vector((math.cos(az), math.sin(az), 0.0))
            fdir = (horiz * 0.35 + Vector((0.0, 0.0, rng.uniform(1.15, 1.45)))).normalized()
            add_curved_foliage_card(
                bm_sedge,
                origin=horiz * rng.uniform(0.00, 0.04) + Vector((0.0, 0.0, -0.02)),
                direction=fdir,
                up_hint=Vector((0.0, 0.0, 1.0)),
                length=rng.uniform(0.52, 0.68),
                width=rng.uniform(0.42, 0.54),
                arch_up=0.18,
                droop_tip=0.28,
                camber=0.16,
                roll_deg=rng.uniform(-24.0, 24.0),
                segs_v=3,
                segs_u=2,
            )

        # Outer fanning emerald coastal sedge collar cards (14 curved cards, full 360 volume!)
        for i in range(14):
            az = (i / 14.0) * math.tau + rng.uniform(-0.18, 0.18)
            horiz = Vector((math.cos(az), math.sin(az), 0.0))
            elev = rng.uniform(0.46, 0.96)
            fdir = (horiz + Vector((0.0, 0.0, elev))).normalized()
            orig = horiz * rng.uniform(0.02, 0.12) + Vector((0.0, 0.0, -0.02))
            add_curved_foliage_card(
                bm_sedge,
                origin=orig,
                direction=fdir,
                up_hint=Vector((0.0, 0.0, 1.0)),
                length=rng.uniform(0.56, 0.80),
                width=rng.uniform(0.46, 0.62),
                arch_up=0.22,
                droop_tip=0.38,
                camber=0.14,
                roll_deg=rng.uniform(-24.0, 24.0),
                segs_v=3,
                segs_u=2,
            )

        # Inner blooming rosette core (7 tilted 28 deg-52 deg flower sprays rooted at center r=0..0.04 so
        # BOTH overhead AND low player camera see a dense overflowing flower cushion!)
        for i in range(7):
            az = (i / 7.0) * math.tau + rng.uniform(-0.22, 0.22)
            horiz = Vector((math.cos(az), math.sin(az), 0.0))
            # 32 deg-52 deg elevation tilt so petals face both sky AND player eye level!
            tilt_rad = math.radians(rng.uniform(34.0, 54.0))
            fdir = (horiz * math.cos(tilt_rad) + Vector((0.0, 0.0, math.sin(tilt_rad)))).normalized()
            orig = horiz * rng.uniform(0.00, 0.04) + Vector((0.0, 0.0, -0.01))
            tgt = bm_gold if (i % 2 == 0) else bm_azure
            add_curved_foliage_card(
                tgt,
                origin=orig,
                direction=fdir,
                up_hint=Vector((0.0, 0.0, 1.0)),
                length=rng.uniform(0.58, 0.78),
                width=rng.uniform(0.46, 0.60),
                arch_up=0.22,
                droop_tip=0.18,
                camber=0.16,
                roll_deg=rng.uniform(-42.0, 42.0),
                segs_v=3,
                segs_u=2,
            )

        # Outer multi-angle tilted wildflower ring (12 tilted 25 deg-48 deg sprays facing camera & sky!)
        for i in range(12):
            az = (i / 12.0) * math.tau + rng.uniform(-0.18, 0.18) + 0.28
            horiz = Vector((math.cos(az), math.sin(az), 0.0))
            tilt_rad = math.radians(rng.uniform(26.0, 48.0))
            fdir = (horiz * math.cos(tilt_rad) + Vector((0.0, 0.0, math.sin(tilt_rad)))).normalized()
            orig = horiz * rng.uniform(0.02, 0.11) + Vector((0.0, 0.0, -0.01))
            tgt = bm_gold if (i % 2 == 1) else bm_azure
            add_curved_foliage_card(
                tgt,
                origin=orig,
                direction=fdir,
                up_hint=Vector((0.0, 0.0, 1.0)),
                length=rng.uniform(0.62, 0.86),
                width=rng.uniform(0.48, 0.62),
                arch_up=0.20,
                droop_tip=0.22,
                camber=0.15,
                roll_deg=rng.uniform(-38.0, 38.0),
                segs_v=3,
                segs_u=2,
            )

        return [
            o for o in [
                make_mesh_obj("tel_surf_wf01_humus", bm_humus, cache.get("humus_moss"), smooth=True, recalc=True),
                make_mesh_obj("tel_surf_wf01_sedge", bm_sedge, cache.get("sedge_collar"), smooth=True, recalc=False),
                make_mesh_obj("tel_surf_wf01_gold", bm_gold, cache.get("wildflower_gold"), smooth=True, recalc=False),
                make_mesh_obj("tel_surf_wf01_azure", bm_azure, cache.get("wildflower_azure"), smooth=True, recalc=False),
            ] if o is not None
        ]

    models_dir = pack_dir / "models"
    builders = [
        ("pr_tel_surf_tree_01", build_tree_01, -0.32),
        ("pr_tel_surf_tree_02", build_tree_02, -0.32),
        ("pr_tel_surf_tree_03", build_tree_03, -0.38),
        ("pr_tel_surf_fern_01", build_fern_01, -0.08),
        ("pr_tel_surf_wildflower_01", build_wildflower_01, -0.06),
    ]

    with tempfile.TemporaryDirectory(prefix="pr_tel_surf_flora_") as tmp:
        cache = SurfaceFloraMaterialCache(Path(tmp))
        for stem, fn, min_z in builders:
            if only_stems and stem not in only_stems:
                continue
            clear_scene()
            cache.reset_for_scene()
            objs = fn(cache)
            tris = sum(sum(max(1, len(p.vertices) - 2) for p in o.data.polygons) for o in objs)
            out_path = models_dir / f"{stem}.glb"
            bmin, bmax = export_odyssey_glb(objs, out_path, target_min_z=min_z)
            sz = tuple(bmax[i] - bmin[i] for i in range(3))
            kb = out_path.stat().st_size / 1024.0
            print(
                f"  [OK] {out_path.name:30s} | {kb:6.1f} KB | tris={tris:5d} | "
                f"size=({sz[0]:.2f},{sz[1]:.2f},{sz[2]:.2f}) "
                f"X=[{bmin[0]:+.2f},{bmax[0]:+.2f}] Y=[{bmin[1]:+.2f},{bmax[1]:+.2f}] Z=[{bmin[2]:+.2f},{bmax[2]:+.2f}]"
            )


def main() -> None:
    argv = sys.argv[1:]
    if "--" in argv:
        argv = argv[argv.index("--") + 1:]

    ap = argparse.ArgumentParser(description="Build Telos IV Surface (`231tel`) botanical flora GLBs and grass atlas.")
    ap.add_argument("--pack-dir", default=None, help="Path to Project Redemption pack/ directory.")
    ap.add_argument("--only", default=None, help="Comma-separated model stems to build.")
    ap.add_argument("--grass-tex", action="store_true", help="Also generate 1024x1024 individual-blade grass atlas.")
    ap.add_argument("--grass-only", action="store_true", help="Generate ONLY the grass atlas (no Blender needed).")
    ap.add_argument("--emissive", default=None, help="Optional R,G,B Grass_Emissive calibration for grass atlas.")
    ap.add_argument("--rooms", default=None, help="Optional comma-separated 231tel room names for room-scoped overrides.")
    args = ap.parse_args(argv)

    pack_dir = resolve_pack_dir(args.pack_dir)
    print(f"[build_telos_surface_flora] pack_dir = {pack_dir}")

    emissive_tuple = None
    if args.emissive:
        parts = [float(x.strip()) for x in args.emissive.split(",")]
        if len(parts) == 3:
            emissive_tuple = (parts[0], parts[1], parts[2])
    room_list = [r.strip() for r in args.rooms.split(",") if r.strip()] if args.rooms else None

    if args.grass_only or args.grass_tex:
        build_grass_textures(pack_dir, emissive=emissive_tuple, rooms=room_list)

    if not args.grass_only:
        only_stems = {s.strip() for s in args.only.split(",") if s.strip()} if args.only else None
        _build_3d_models(pack_dir, only_stems=only_stems)


if __name__ == "__main__":
    main()
