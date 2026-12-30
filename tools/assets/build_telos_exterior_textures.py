#!/usr/bin/env python3
"""
Clean-Room 3951 BBY Telos Citadel Station Exterior Skyline, Superstructure & Siege Texture Overhaul.

Generates 11 crisp high-resolution (1024x1024; 512x512 for additive viewport glass) clean-room
procedural PNG overrides into `pack/textures/overrides/` for the exterior orbital backdrop rooms
across Telos Citadel Station (`201TEL15`, `202TEL06`, `203TELo`, `204TELo`, `208TELo`, `209TELo`,
`221TELc`, `222TEL06`) and interior viewport glass (`TEL_Wn03`):

  - `tel_sstn2.png`  (1024x1024 RGB)  : Illuminated Republic tower window bays (cool cyan + warm ivory)
  - `tel_sstn7.png`  (1024x1024 RGB)  : Red-Alert Sith Siege illuminated tower window bays (`221/222tel`)
  - `tel_bdrp.png`   (1024x1024 RGBA) : 4-band punchthrough distant Citadel skyline + pixel-locked window overlay
  - `tel_sstn.png`   (1024x1024 RGBA) : Exterior durasteel hull cladding (`CM_baremetal` envmap alpha)
  - `tel_sstn3.png`  (1024x1024 RGBA) : Octagonal armored station bulkhead panels (`CM_baremetal` alpha)
  - `tel_sstn4.png`  (1024x1024 RGBA) : Punchthrough rooftop comms spires, truss masts & sensor gantries
  - `tel_sstn5.png`  (1024x1024 RGBA) : Interlocking modular exterior armor blocks (`CM_baremetal` alpha)
  - `tel_sstn6.png`  (1024x1024 RGBA) : Vertical exterior structural hull ribs (`CM_baremetal` alpha)
  - `tel_stsf.png`   (1024x1024 RGBA) : Punchthrough undercarriage girder & conduit lattice
  - `tel_rav.png`    (1024x1024 RGBA) : Punchthrough silhouette of Darth Nihilus's shattered *Ravager*
  - `tel_wn03.png`   (512x512 RGBA)   : Clean anti-reflective orbital viewport glass sheen (additive)

100% clean-room procedural synthesis (NumPy + Pillow). All PNGs are authored upright top-down
(`texture_upgrade.rs::decode_override_png` flips scanlines to KOTOR II TPC bottom-up order via
`PR_OVR_PNG_V2_VFLIP`) and strictly honor vanilla UV layouts, alpha semantics, and bloom-safe
luminance caps (<= 212/255).
"""
from __future__ import annotations

import argparse
import math
import sys
import time
from concurrent.futures import ThreadPoolExecutor
from pathlib import Path
from typing import Callable

import numpy as np
from PIL import Image, ImageDraw, ImageFilter

_TOOLS_DIR = Path(__file__).resolve().parent
if str(_TOOLS_DIR) not in sys.path:
    sys.path.insert(0, str(_TOOLS_DIR))
import build_telos_textures as btt  # noqa: E402

REPO_ROOT = _TOOLS_DIR.parent.parent
OUT_DIR = REPO_ROOT / "pack" / "textures" / "overrides"


def _save_png(
    name: str,
    rgb: np.ndarray,
    alpha: np.ndarray | None = None,
    max_rgb: float = 212.0,
) -> Path:
    OUT_DIR.mkdir(parents=True, exist_ok=True)
    out_path = OUT_DIR / f"{name}.png"
    rgb_u8 = np.clip(rgb, 0.0, max_rgb).astype(np.uint8)
    if alpha is not None:
        rgba = np.dstack([rgb_u8, np.clip(alpha, 0, 255).astype(np.uint8)])
        Image.fromarray(rgba, mode="RGBA").save(out_path, optimize=False, compress_level=6)
    else:
        Image.fromarray(rgb_u8, mode="RGB").save(out_path, optimize=False, compress_level=6)
    return out_path


def _dilate_punchthrough_rgb(rgb: np.ndarray, alpha_mask: np.ndarray, passes: int = 3) -> np.ndarray:
    """Bleeds opaque edge RGB into neighboring transparent pixels so GPU mipmaps have zero halos."""
    cur = rgb.astype(np.float32).copy()
    valid = (alpha_mask >= 128)
    for _ in range(passes):
        nxt = cur.copy()
        nxt_valid = valid.copy()
        acc = np.zeros_like(cur)
        cnt = np.zeros(valid.shape, dtype=np.float32)
        for dy in (-1, 0, 1):
            for dx in (-1, 0, 1):
                if dy == 0 and dx == 0:
                    continue
                sv = np.roll(np.roll(valid, dy, axis=0), dx, axis=1)
                sc = np.roll(np.roll(cur, dy, axis=0), dx, axis=1)
                m = (~valid) & sv
                if np.any(m):
                    acc[m] += sc[m]
                    cnt[m] += 1.0
        fill = (~valid) & (cnt > 0.0)
        if not np.any(fill):
            break
        nxt[fill] = acc[fill] / cnt[fill][:, None]
        nxt_valid[fill] = True
        cur = nxt
        valid = nxt_valid
    return cur


# ============================================================================
# 1. Illuminated Citadel Station Exterior Windows (`tel_sstn2`, `tel_sstn7`)
# ============================================================================

# Exact 8-row bay layouts matching vanilla `tel_sstn2.tpc` and `tel_sstn7.tpc` 1:1.
# Each entry is (start_col, span_cols, is_lit) over 8 columns (128px each in 1024px texture).
_WINDOW_GRID_LAYOUT: list[list[tuple[int, int, bool]]] = [
    [(0, 2, True), (2, 2, True), (4, 1, False), (5, 3, True)],                      # row 0 (cool cyan)
    [(0, 1, True), (1, 1, True), (2, 1, False), (3, 1, True), (4, 2, True), (6, 2, False)],  # row 1
    [(0, 2, True), (2, 2, True), (4, 4, True)],                                     # row 2
    [(0, 4, True), (4, 2, True), (6, 2, True)],                                     # row 3
    [(0, 1, True), (1, 1, False), (2, 2, True), (4, 2, True), (6, 1, False), (7, 1, True)],  # row 4 (warm ivory)
    [(0, 1, True), (1, 1, True), (2, 1, True), (3, 2, False), (5, 3, True)],        # row 5
    [(0, 4, True), (4, 1, True), (5, 1, True), (6, 1, True), (7, 1, True)],         # row 6
    [(0, 1, True), (1, 1, True), (2, 1, True), (3, 1, True), (4, 3, True), (7, 1, True)],    # row 7
]


def _build_station_windows(name: str, siege: bool) -> Path:
    size = 1024
    cell = size // 8  # 128 px
    rng = np.random.default_rng(707 if siege else 202)

    # Dark anodized Republic exterior window-frame substrate (deep blue-slate / charred crimson)
    frame_base = (20.0, 10.0, 11.0) if siege else (15.0, 24.0, 34.0)
    rgb = np.zeros((size, size, 3), dtype=np.float32)
    rgb[:, :, 0] = frame_base[0]
    rgb[:, :, 1] = frame_base[1]
    rgb[:, :, 2] = frame_base[2]

    # Subtle brushed frame metal variation
    frame_noise = (btt.periodic_noise(size, 711 if siege else 211, 4.0, 64.0, 1.4) - 0.5) * 9.0
    rgb += frame_noise[:, :, None]

    for row_idx, bays in enumerate( _WINDOW_GRID_LAYOUT ):
        y0 = row_idx * cell
        y1 = y0 + cell
        is_cool_tier = (row_idx < 4)

        for col_start, span, is_lit in bays:
            x0 = col_start * cell
            x1 = (col_start + span) * cell
            bw = x1 - x0
            bh = cell

            # Recessed architectural steel casing & beveled sill/lintel
            pad_x = 9
            pad_top = 12
            pad_bot = 11
            ix0, ix1 = x0 + pad_x, x1 - pad_x
            iy0, iy1 = y0 + pad_top, y1 - pad_bot
            iw, ih = ix1 - ix0, iy1 - iy0

            # Outer beveled frame rim highlight
            frame_rim = np.array([46.0, 24.0, 24.0] if siege else ([34.0, 56.0, 82.0] if is_cool_tier else [54.0, 52.0, 44.0]), dtype=np.float32)
            rgb[y0 + 3 : y0 + 8, x0 + 3 : x1 - 3] = frame_rim * 0.85
            rgb[y1 - 6 : y1 - 2, x0 + 3 : x1 - 3] = frame_rim * 0.55
            rgb[y0 + 3 : y1 - 2, x0 + 3 : x0 + 7] = frame_rim * 0.72
            rgb[y0 + 3 : y1 - 2, x1 - 7 : x1 - 3] = frame_rim * 0.72

            if not is_lit:
                # Powered-down office/quarters bay: dark reflective glass with faint structural mullions
                yy_u = np.linspace(0.0, 1.0, ih, dtype=np.float32)[:, None]
                xx_u = np.linspace(0.0, 1.0, iw, dtype=np.float32)[None, :]
                dark_glass = np.array([10.0, 6.0, 7.0] if siege else [7.0, 13.0, 20.0], dtype=np.float32)
                sheen = np.exp(-((xx_u - 0.35) ** 2 + (yy_u - 0.35) ** 2) / 0.35) * (6.0 if siege else 11.0)
                rgb[iy0:iy1, ix0:ix1] = dark_glass[None, None, :] + sheen[:, :, None]
                # Subtle dark vertical mullions
                n_panes = span * 2
                for p in range(1, n_panes):
                    mx = ix0 + int(round(iw * p / n_panes))
                    rgb[iy0:iy1, mx - 2 : mx + 2] *= 0.45
                continue

            # Lit interior architectural bay: crisp recessed ceiling troffer lighting, room depth
            # gradient, vertical steel mullions, translucent architectural louvers, & subtle silhouettes!
            yy = np.linspace(0.0, 1.0, ih, dtype=np.float32)[:, None]
            xx = np.linspace(0.0, 1.0, iw, dtype=np.float32)[None, :]

            if siege:
                # Emergency crimson-amber klaxon lighting (bloom-safe, dramatic, NOT blown-out pink!)
                if is_cool_tier:
                    top_col = np.array([164.0, 66.0, 56.0], dtype=np.float32)
                    mid_col = np.array([124.0, 44.0, 38.0], dtype=np.float32)
                    bot_col = np.array([58.0, 22.0, 22.0], dtype=np.float32)
                    strip_col = np.array([204.0, 108.0, 82.0], dtype=np.float32)
                else:
                    top_col = np.array([172.0, 78.0, 50.0], dtype=np.float32)
                    mid_col = np.array([130.0, 52.0, 34.0], dtype=np.float32)
                    bot_col = np.array([62.0, 24.0, 18.0], dtype=np.float32)
                    strip_col = np.array([208.0, 126.0, 78.0], dtype=np.float32)
            elif is_cool_tier:
                # Crisp Republic Control / Operations ice-cyan lighting (refined, zero nuclear bloom!)
                top_col = np.array([126.0, 184.0, 206.0], dtype=np.float32)
                mid_col = np.array([74.0, 146.0, 182.0], dtype=np.float32)
                bot_col = np.array([34.0, 74.0, 110.0], dtype=np.float32)
                strip_col = np.array([182.0, 208.0, 212.0], dtype=np.float32)
            else:
                # Warm Residential / Promenade ivory-gold interior lighting
                top_col = np.array([196.0, 190.0, 158.0], dtype=np.float32)
                mid_col = np.array([154.0, 146.0, 116.0], dtype=np.float32)
                bot_col = np.array([86.0, 78.0, 58.0], dtype=np.float32)
                strip_col = np.array([210.0, 204.0, 178.0], dtype=np.float32)

            # Per-bay subtle tonal & occupancy variation so towers look genuinely inhabited!
            bay_gain = float(rng.uniform(0.84, 1.04))
            # Vertical room-interior light falloff: bright ceiling troffers -> mid wall -> lower parapet
            t_hi = np.clip(yy / 0.55, 0.0, 1.0)
            t_lo = np.clip((yy - 0.55) / 0.45, 0.0, 1.0)
            bay = (top_col[None, None, :] * (1.0 - t_hi[:, :, None]) + mid_col[None, None, :] * t_hi[:, :, None])
            bay = bay * (1.0 - t_lo[:, :, None]) + bot_col[None, None, :] * t_lo[:, :, None]
            bay *= bay_gain

            # Crisp recessed ceiling linear light fixtures near top (`yy = 0.08..0.20`)
            n_fixtures = max(2, span * 2)
            fix_x = np.clip(np.cos((xx * n_fixtures - 0.5) * math.pi * 2.0), 0.0, 1.0) ** 3.0
            fix_y = np.exp(-((yy - 0.14) / 0.055) ** 2)
            bay = bay * (1.0 - (fix_y * fix_x * 0.65)[:, :, None]) + strip_col[None, None, :] * (fix_y * fix_x * 0.65)[:, :, None]

            # Subtle horizontal venetian / architectural louver ribs on lower half of office glass
            louver = 1.0 - 0.14 * np.exp(-((np.sin(yy * math.pi * 11.0)) / 0.25) ** 2) * np.clip((yy - 0.25) * 2.0, 0.0, 1.0)
            bay *= louver[:, :, None]

            # Interior architectural silhouettes (structural columns, holo-consoles, partitions)
            n_props = span * 3 + 2
            for _ in range(n_props):
                kind = int(rng.integers(0, 3))
                px0 = int(rng.integers(4, max(5, iw - 24)))
                if kind == 0:
                    # Interior load-bearing pillar
                    pw = int(rng.integers(6, 13))
                    bay[:, px0 : min(iw, px0 + pw)] *= float(rng.uniform(0.28, 0.48))
                elif kind == 1:
                    # Console / desk bank silhouette in lower half
                    pw = int(rng.integers(14, 34))
                    py_top = int(rng.uniform(0.56, 0.74) * ih)
                    bay[py_top:, px0 : min(iw, px0 + pw)] *= float(rng.uniform(0.32, 0.52))
                else:
                    # Bright computer terminal / wall display screen inside room!
                    pw = int(rng.integers(8, 18))
                    py0 = int(rng.uniform(0.46, 0.66) * ih)
                    py1 = min(ih - 6, py0 + int(rng.integers(8, 16)))
                    scr_c = strip_col if not siege else np.array([196.0, 92.0, 62.0], dtype=np.float32)
                    bay[py0:py1, px0 : min(iw, px0 + pw)] = bay[py0:py1, px0 : min(iw, px0 + pw)] * 0.4 + scr_c * 0.6

            # Subtle diagonal specular glass sheen across the whole bay
            sheen = np.exp(-(((xx - 0.28) * 1.4 + (yy - 0.32)) ** 2) / 0.08) * 16.0
            bay += sheen[:, :, None]

            # Crisp exterior transom bar (`yy ≈ 0.30`) and vertical structural steel mullions
            mullion_col = np.array([22.0, 12.0, 13.0] if siege else [18.0, 26.0, 36.0], dtype=np.float32)
            ty = int(round(ih * 0.28))
            bay[ty - 2 : ty + 2, :] = bay[ty - 2 : ty + 2, :] * 0.22 + mullion_col * 0.78
            n_mull = span * 2
            for m_i in range(1, n_mull):
                mx = int(round(iw * m_i / n_mull))
                mw = 3 if (m_i % 2 == 0) else 2
                bay[:, max(0, mx - mw) : min(iw, mx + mw)] = mullion_col

            # Subtle top/bottom recessed shadow inside window aperture
            edge_ao_y = np.clip(np.minimum(yy / 0.08, (1.0 - yy) / 0.08), 0.35, 1.0)
            edge_ao_x = np.clip(np.minimum(xx / (0.04 / span), (1.0 - xx) / (0.04 / span)), 0.45, 1.0)
            bay *= (edge_ao_y * edge_ao_x)[:, :, None]

            rgb[iy0:iy1, ix0:ix1] = bay

    return _save_png(name, rgb, max_rgb=212.0)


def build_tel_sstn2() -> Path:
    return _build_station_windows("tel_sstn2", siege=False)


def build_tel_sstn7() -> Path:
    return _build_station_windows("tel_sstn7", siege=True)


# ============================================================================
# 2. 4-Band Distant Citadel Skyline Backdrop (`tel_bdrp.png`, 1024x1024 RGBA)
# ============================================================================

def build_tel_bdrp() -> Path:
    """
    1024x1024 crisp punchthrough 4-band distant Citadel Station skyline:
      - Band 0 (y=  0..255): Siege `Object25` emissive red-alert window overlay
      - Band 1 (y=256..511): Siege `SStn_BkDrp` silhouette hull superstructure
      - Band 2 (y=512..767): Normal `Object25` emissive cyan/ivory window overlay
      - Band 3 (y=768..1023): Normal `SStn_BkDrp` silhouette hull superstructure
    Bands 0<->1 and 2<->3 are generated from the EXACT SAME building blueprint so emissive windows
    register pixel-for-pixel onto the hull silhouettes with zero floating artifacts!
    """
    W_T = 1024
    BH = 256

    # Define a rich, seamlessly wrapping Old Republic Citadel Station skyline blueprint across x=[0..1024).
    # Each tower: (xc, half_w_bot, half_w_top, y_top, tier_list, has_antennas, tint_mode)
    # y_top is in [0..BH) where BH-1 is bottom deck; kept around y_top=78..162 so upper sky shines cleanly!
    towers = [
        # (xc, hwb, hwt, y_top, [(ty0, ty1, w_scale, win_rows, tint)], antennas)
        (64,  58, 46, 146, [(146, 166, 0.92, 2, "cyan"), (174, 256, 1.00, 3, "warm")], [(42, 108), (78, 122)]),
        (184, 74, 56, 106, [(106, 132, 0.88, 2, "cyan"), (138, 174, 0.96, 2, "cyan"), (182, 256, 1.00, 3, "warm")], [(162, 66), (196, 78), (218, 88)]),
        (308, 66, 54, 152, [(152, 178, 0.94, 2, "warm"), (186, 256, 1.00, 2, "cyan")], [(296, 120)]),
        (422, 60, 48, 136, [(136, 162, 0.90, 2, "warm"), (170, 256, 1.00, 3, "warm")], [(404, 96), (434, 106)]),
        (572, 118, 94, 94, [(94, 122, 0.84, 2, "cyan"), (128, 164, 0.94, 2, "warm"), (172, 256, 1.00, 3, "warm")], [(532, 54), (586, 62), (638, 74)]),
        (728, 56, 46, 158, [(158, 182, 0.94, 2, "cyan"), (190, 256, 1.00, 2, "warm")], [(726, 126)]),
        (856, 82, 62, 108, [(108, 134, 0.86, 2, "cyan"), (140, 176, 0.95, 2, "cyan"), (184, 256, 1.00, 3, "warm")], [(834, 68), (874, 78), (902, 90)]),
        (968, 64, 52, 148, [(148, 174, 0.94, 2, "warm"), (182, 256, 1.00, 2, "cyan")], [(964, 114)]),
    ]

    def render_pair(siege: bool) -> tuple[np.ndarray, np.ndarray, np.ndarray, np.ndarray]:
        hull_rgb = np.zeros((BH, W_T, 3), dtype=np.float32)
        hull_a = np.zeros((BH, W_T), dtype=np.uint8)
        win_rgb = np.zeros((BH, W_T, 3), dtype=np.float32)
        win_a = np.zeros((BH, W_T), dtype=np.uint8)

        rng = np.random.default_rng(909 if siege else 404)
        tex_n = (btt.periodic_noise(W_T, 913 if siege else 413, 6.0, 96.0, 1.35)[:BH] - 0.5) * 18.0

        # Background lower connecting skyway spine & base deck (`y = 192..255`)
        hull_a[194:, :] = 255
        base_col = np.array([36.0, 26.0, 26.0] if siege else [34.0, 42.0, 52.0], dtype=np.float32)
        hull_rgb[194:, :] = base_col[None, None, :] + tex_n[194:, :, None] * 0.65
        # Structural bridge ribs along lower connecting deck
        for bx in range(0, W_T, 32):
            hull_rgb[194:, bx : bx + 3] *= 0.68

        # Horizontal connecting transit viaducts between mid-level towers
        for vy0, vy1 in [(166, 176), (206, 218)]:
            hull_a[vy0:vy1, :] = 255
            vcol = np.array([48.0, 34.0, 32.0] if siege else [48.0, 58.0, 70.0], dtype=np.float32)
            hull_rgb[vy0:vy1, :] = vcol[None, None, :] + tex_n[vy0:vy1, :, None] * 0.5

        for xc, hwb, hwt, y_top, tiers, antennas in towers:
            # Draw rooftop communications masts & sensor antennas first (behind upper parapet)
            for ax_c, ay_top in antennas:
                ax_m = ax_c % W_T
                mast_col = np.array([62.0, 44.0, 42.0] if siege else [66.0, 78.0, 92.0], dtype=np.float32)
                for ay in range(max(12, ay_top), min(BH, y_top + 6)):
                    half_m = 1 if ay > ay_top + 16 else 0
                    for dx_m in range(-half_m, half_m + 1):
                        px = (ax_m + dx_m) % W_T
                        hull_a[ay, px] = 255
                        hull_rgb[ay, px] = mast_col
                # Crossbar sensor array
                cy_bar = min(y_top - 4, ay_top + 12)
                if cy_bar > 14:
                    for dx_m in range(-6, 7):
                        px = (ax_m + dx_m) % W_T
                        hull_a[cy_bar, px] = 255
                        hull_rgb[cy_bar, px] = mast_col
                # Crisp red/amber aviation beacon at tip of tallest spires (registered in BOTH hull & win overlay!)
                if ay_top < 95:
                    b_col = np.array([196.0, 54.0, 42.0], dtype=np.float32)
                    for dy_b in (-1, 0, 1):
                        for dx_b in (-1, 0, 1):
                            if abs(dy_b) + abs(dx_b) <= 1:
                                py = max(4, min(BH - 1, ay_top + dy_b))
                                px = (ax_m + dx_b) % W_T
                                win_a[py, px] = 255
                                win_rgb[py, px] = b_col
                                hull_a[py, px] = 255
                                hull_rgb[py, px] = b_col * 0.75

            # Draw stepped sloped Old Republic superstructure body
            for y in range(y_top, BH):
                frac = (y - y_top) / max(BH - y_top, 1)
                hw = int(round(hwt + (hwb - hwt) * (frac ** 0.85)))
                for dx_p in range(-hw, hw + 1):
                    px = (xc + dx_p) % W_T
                    u_f = (dx_p + hw) / max(2 * hw, 1)
                    # Faceted 3D trapezoidal shading (brighter left-top catch-light, darker right flank)
                    facet = 0.70 + 0.42 * (1.0 - abs(u_f - 0.34) * 1.45) + 0.16 * (1.0 - frac)
                    base_t = np.array([46.0, 33.0, 33.0] if siege else [44.0, 53.0, 64.0], dtype=np.float32)
                    col = base_t * facet + tex_n[y, px] * 0.72
                    # Horizontal structural panel seams every 18px
                    if (y - y_top) % 18 in (0, 1):
                        col *= 0.66
                    # Vertical structural buttress ribs
                    if abs(dx_p) in (hw - 1, hw, int(hw * 0.55)):
                        col *= 0.76
                    # Sunlit upper parapet coping edge
                    if y - y_top <= 2:
                        col += np.array([32.0, 22.0, 20.0] if siege else [34.0, 44.0, 54.0], dtype=np.float32)
                    hull_a[y, px] = 255
                    hull_rgb[y, px] = col

            # Stamp crisp illuminated window ribbons onto BOTH hull (recessed) AND win_overlay (emissive!)
            for ty0, ty1, w_scale, n_rows, tint in tiers:
                span_h = ty1 - ty0
                for r_i in range(n_rows):
                    wy0 = ty0 + int(round((r_i + 0.28) * span_h / n_rows))
                    wy1 = min(BH - 2, wy0 + max(4, int(round(span_h / n_rows * 0.42))))
                    frac = (wy0 - y_top) / max(BH - y_top, 1)
                    hw = int(round((hwt + (hwb - hwt) * (frac ** 0.85)) * w_scale)) - 6
                    if hw < 10:
                        continue
                    # Recessed dark steel window trough in hull band
                    for y in range(max(y_top + 2, wy0 - 1), min(BH, wy1 + 1)):
                        for dx_p in range(-hw, hw + 1):
                            px = (xc + dx_p) % W_T
                            hull_rgb[y, px] *= 0.34
                    # Crisp mullioned lit office window bays in win_overlay (and base tint in hull)
                    bay_step = 11
                    for bx_off in range(-hw + 2, hw - 4, bay_step):
                        lit_on = rng.random() > 0.22
                        if not lit_on:
                            continue
                        gain = float(rng.uniform(0.76, 1.0))
                        if siege:
                            wc = np.array([186.0, 70.0, 52.0] if tint == "cyan" else [196.0, 96.0, 56.0], dtype=np.float32) * gain
                        elif tint == "cyan":
                            wc = np.array([104.0, 178.0, 206.0], dtype=np.float32) * gain
                        else:
                            wc = np.array([196.0, 190.0, 152.0], dtype=np.float32) * gain
                        for y in range(wy0, wy1):
                            y_grad = 1.0 - 0.24 * ((y - wy0) / max(wy1 - wy0, 1))
                            for dx_k in range(0, min(8, hw - bx_off)):
                                px = (xc + bx_off + dx_k) % W_T
                                win_a[y, px] = 255
                                win_rgb[y, px] = wc * y_grad
                                hull_rgb[y, px] = wc * y_grad * 0.72

        hull_rgb = _dilate_punchthrough_rgb(hull_rgb, hull_a, passes=3)
        win_rgb = _dilate_punchthrough_rgb(win_rgb, win_a, passes=2)
        return win_rgb, win_a, hull_rgb, hull_a

    s_w_rgb, s_w_a, s_h_rgb, s_h_a = render_pair(siege=True)
    n_w_rgb, n_w_a, n_h_rgb, n_h_a = render_pair(siege=False)

    full_rgb = np.vstack([s_w_rgb, s_h_rgb, n_w_rgb, n_h_rgb])
    full_a = np.vstack([s_w_a, s_h_a, n_w_a, n_h_a])
    return _save_png("tel_bdrp", full_rgb, full_a, max_rgb=212.0)


# ============================================================================
# 3. Exterior Citadel Superstructure Bulkhead Textures (`tel_sstn`, `3`, `5`, `6`)
# ============================================================================

def build_tel_sstn() -> Path:
    """1024x1024 exterior Republic durasteel station cladding w/ recessed conduit trough (`CM_baremetal`)."""
    s = 1024
    rgb, h = btt.make_metal_canvas(s, (86.0, 91.0, 98.0), seed=3101, vertical_brush=True, grain_amp=12.0, mottle_amp=16.0, warm_grime=0.14)

    # Match vanilla `tel_sstn.tpc` panel architecture:
    # Vertical major column seams at x=0.22, 0.60; horizontal mid-band seam + recessed conduit trough at y=0.58..0.72
    btt.carve_vline(h, 0.215, width_px=10, depth=0.28)
    btt.carve_vline(h, 0.595, width_px=10, depth=0.28)
    btt.carve_hline(h, 0.28, width_px=6, depth=0.18)
    btt.carve_hline(h, 0.575, width_px=10, depth=0.30)
    btt.carve_hline(h, 0.725, width_px=10, depth=0.30)

    # Recessed dark horizontal structural conduit channel (`y = 0.585..0.715`)
    y0, y1 = int(0.585 * s), int(0.715 * s)
    h[y0:y1, :] -= 0.26
    rgb[y0:y1, :] *= 0.42
    # Armored horizontal bridge beam across channel in center bay (`x = 0.22..0.59, y = 0.62..0.68`)
    bx0, bx1 = int(0.22 * s), int(0.59 * s)
    by0, by1 = int(0.625 * s), int(0.680 * s)
    h[by0:by1, bx0:bx1] += 0.30
    rgb[by0:by1, bx0:bx1] = rgb[by0:by1, bx0:bx1] * 1.9 + np.array([22.0, 24.0, 28.0], dtype=np.float32)

    # Inset armored service hatches matching vanilla panel subdivisions
    btt.carve_rect_bevel(h, 0.25, 0.05, 0.56, 0.54, delta=-0.16, bevel_px=6)
    btt.carve_rect_bevel(h, 0.64, 0.05, 0.96, 0.26, delta=-0.14, bevel_px=6)
    btt.carve_rect_bevel(h, 0.64, 0.31, 0.96, 0.54, delta=-0.14, bevel_px=6)
    btt.carve_rect_bevel(h, 0.25, 0.76, 0.56, 0.96, delta=-0.16, bevel_px=6)
    btt.carve_rect_bevel(h, 0.70, 0.76, 0.96, 0.96, delta=-0.16, bevel_px=6)
    btt.carve_rect_bevel(h, 0.03, 0.76, 0.18, 0.94, delta=-0.14, bevel_px=5)

    # Subtle panel-to-panel tonal shift for real modular Republic hull depth
    rgb[: int(0.57 * s), int(0.22 * s) : int(0.59 * s)] *= 1.07
    rgb[int(0.73 * s) :, int(0.60 * s) :] *= 0.93

    # Corner machined bolts along major armor plates
    for cx, cy in [(0.26, 0.07), (0.55, 0.07), (0.26, 0.52), (0.55, 0.52), (0.26, 0.78), (0.55, 0.78), (0.72, 0.78), (0.94, 0.78)]:
        btt.carve_bolt(h, rgb, cx, cy, r_px=6.0)

    shaded, ao, _ = btt.height_shade(rgb, h, bump_strength=20.0, ao_strength=0.52, edge_wear=0.18, grime_drips=0.22, drip_seed=3105)
    alpha = btt.envmap_alpha(ao, h, base_alpha=218.0, seed=3109)
    return _save_png("tel_sstn", shaded, alpha)


def build_tel_sstn3() -> Path:
    """1024x1024 iconic octagonal exterior Citadel Station bulkhead plating (`CM_baremetal`)."""
    s = 1024
    rgb, h = btt.make_metal_canvas(s, (78.0, 82.0, 88.0), seed=3301, vertical_brush=False, grain_amp=12.0, mottle_amp=15.0, warm_grime=0.13)

    # Outer 3x3 framing grid lines matching vanilla `tel_sstn3.tpc`
    btt.carve_hline(h, 0.25, width_px=9, depth=0.26)
    btt.carve_hline(h, 0.75, width_px=9, depth=0.26)
    btt.carve_vline(h, 0.33, width_px=8, depth=0.22, y0_f=0.0, y1_f=0.25)
    btt.carve_vline(h, 0.67, width_px=8, depth=0.22, y0_f=0.0, y1_f=0.25)
    btt.carve_vline(h, 0.33, width_px=8, depth=0.22, y0_f=0.75, y1_f=1.0)
    btt.carve_vline(h, 0.67, width_px=8, depth=0.22, y0_f=0.75, y1_f=1.0)
    btt.carve_vline(h, 0.17, width_px=8, depth=0.22, y0_f=0.25, y1_f=0.75)
    btt.carve_vline(h, 0.83, width_px=8, depth=0.22, y0_f=0.25, y1_f=0.75)

    # Iconic central beveled octagonal bulkhead panel (`x = 0.21..0.79, y = 0.26..0.74`)
    oct_pts = [
        (0.33, 0.26), (0.67, 0.26),
        (0.79, 0.38), (0.79, 0.62),
        (0.67, 0.74), (0.33, 0.74),
        (0.21, 0.62), (0.21, 0.38),
    ]
    oct_outer = btt.draw_poly_height(s, oct_pts, fill=1.0, blur_r=2.0)
    oct_inner_pts = [
        (0.345, 0.285), (0.655, 0.285),
        (0.765, 0.395), (0.765, 0.605),
        (0.655, 0.715), (0.345, 0.715),
        (0.235, 0.605), (0.235, 0.395),
    ]
    oct_inner = btt.draw_poly_height(s, oct_inner_pts, fill=1.0, blur_r=1.5)
    groove = np.clip(oct_outer - oct_inner, 0.0, 1.0)
    h -= groove * 0.28
    h += oct_inner * 0.07
    rgb *= (1.0 + oct_inner[:, :, None] * 0.06)

    # Corner machined fasteners around outer corners of octagon & top/bottom bays
    for cx, cy in [(0.35, 0.30), (0.65, 0.30), (0.35, 0.70), (0.65, 0.70), (0.06, 0.06), (0.94, 0.06), (0.06, 0.94), (0.94, 0.94)]:
        btt.carve_bolt(h, rgb, cx, cy, r_px=6.5)

    shaded, ao, _ = btt.height_shade(rgb, h, bump_strength=22.0, ao_strength=0.52, edge_wear=0.20, grime_drips=0.18, drip_seed=3305)
    alpha = btt.envmap_alpha(ao, h, base_alpha=208.0, seed=3309)
    return _save_png("tel_sstn3", shaded, alpha)


def build_tel_sstn5() -> Path:
    """1024x1024 interlocking modular exterior armor hull plates (`CM_baremetal`)."""
    s = 1024
    # Dark recessed structural sub-grid beneath raised interlocking armor plates
    sub_rgb, sub_h = btt.make_metal_canvas(s, (38.0, 42.0, 48.0), seed=3501, vertical_brush=False, grain_amp=10.0, mottle_amp=12.0, warm_grime=0.18)
    sub_h -= 0.22
    # Raised brushed armor alloy
    plate_rgb, plate_h = btt.make_metal_canvas(s, (88.0, 92.0, 98.0), seed=3502, vertical_brush=True, grain_amp=12.5, mottle_amp=16.0, warm_grime=0.13)

    # Exact interlocking plate polygons matching vanilla `tel_sstn5.tpc`
    plates = [
        [(0.04, 0.02), (0.56, 0.02), (0.56, 0.18), (0.04, 0.18)],
        [(0.59, 0.02), (0.98, 0.02), (0.98, 0.19), (0.59, 0.19)],
        [(0.04, 0.20), (0.34, 0.20), (0.34, 0.28), (0.39, 0.28), (0.39, 0.42), (0.34, 0.42), (0.34, 0.54), (0.04, 0.54)],
        [(0.42, 0.21), (0.70, 0.21), (0.70, 0.52), (0.65, 0.52), (0.65, 0.69), (0.50, 0.69), (0.50, 0.52), (0.42, 0.52)],
        [(0.73, 0.22), (0.81, 0.22), (0.81, 0.36), (0.73, 0.36)],
        [(0.73, 0.39), (0.81, 0.39), (0.81, 0.69), (0.73, 0.69)],
        [(0.84, 0.24), (0.98, 0.24), (0.98, 0.56), (0.84, 0.56)],
        [(0.02, 0.58), (0.11, 0.58), (0.11, 0.55), (0.18, 0.55), (0.18, 0.58), (0.32, 0.58), (0.32, 0.98), (0.02, 0.98)],
        [(0.34, 0.55), (0.48, 0.55), (0.48, 0.78), (0.56, 0.78), (0.56, 0.73), (0.83, 0.73), (0.83, 0.98), (0.34, 0.98)],
        [(0.85, 0.58), (0.98, 0.58), (0.98, 0.98), (0.85, 0.98)],
    ]
    mask = np.zeros((s, s), dtype=np.float32)
    tone = np.ones((s, s), dtype=np.float32)
    for idx, poly in enumerate(plates):
        pm = btt.draw_poly_height(s, poly, fill=1.0, blur_r=2.0)
        mask = np.maximum(mask, pm)
        t_val = 0.94 + 0.12 * ((idx * 37) % 5) / 4.0
        tone = tone * (1.0 - pm) + t_val * pm

    rgb = sub_rgb * (1.0 - mask[:, :, None]) + (plate_rgb * tone[:, :, None]) * mask[:, :, None]
    h = sub_h * (1.0 - mask) + (plate_h + 0.18) * mask

    shaded, ao, _ = btt.height_shade(rgb, h, bump_strength=24.0, ao_strength=0.56, edge_wear=0.22, grime_drips=0.20, drip_seed=3505)
    alpha = btt.envmap_alpha(ao, h, base_alpha=214.0, seed=3509)
    return _save_png("tel_sstn5", shaded, alpha)


def build_tel_sstn6() -> Path:
    """1024x1024 vertical structural exterior hull ribs & notched docking tracks (`CM_baremetal`)."""
    s = 1024
    rgb, h = btt.make_metal_canvas(s, (72.0, 77.0, 84.0), seed=3601, vertical_brush=True, grain_amp=13.0, mottle_amp=15.0, warm_grime=0.14)

    # Vertical structural seams matching vanilla `tel_sstn6.tpc`
    for vx, vw, vd in [(0.04, 7, 0.22), (0.255, 8, 0.24), (0.475, 10, 0.30), (0.525, 8, 0.24), (0.815, 7, 0.22)]:
        btt.carve_vline(h, vx, width_px=vw, depth=vd)

    # Interlocking horizontal notch tongues at mid-height (`y = 0.43..0.52` left, `y = 0.56..0.67` right)
    btt.carve_rect_bevel(h, 0.10, 0.43, 0.26, 0.52, delta=-0.18, bevel_px=6)
    btt.carve_rect_bevel(h, 0.52, 0.56, 0.67, 0.67, delta=-0.18, bevel_px=6)

    # Recessed central docking guide track with horizontal ladder rungs (`x = 0.475..0.520`)
    gx0, gx1 = int(0.475 * s), int(0.518 * s)
    h[:, gx0:gx1] -= 0.18
    rgb[:, gx0:gx1] *= 0.68
    for ry in np.linspace(0.08, 0.92, 9):
        btt.carve_hline(h, float(ry), width_px=4, depth=0.22, x0_f=0.475, x1_f=0.520)

    shaded, ao, _ = btt.height_shade(rgb, h, bump_strength=20.0, ao_strength=0.52, edge_wear=0.18, grime_drips=0.16, drip_seed=3605)
    alpha = btt.envmap_alpha(ao, h, base_alpha=212.0, seed=3609)
    return _save_png("tel_sstn6", shaded, alpha)


# ============================================================================
# 4. Punchthrough Rooftop Antennas (`tel_sstn4`) & Undercarriage Grid (`tel_stsf`)
# ============================================================================

def build_tel_sstn4() -> Path:
    """1024x1024 crisp punchthrough rooftop comms spires, truss masts & sensor gantries."""
    s = 1024
    mask_img = Image.new("L", (s, s), 0)
    dr = ImageDraw.Draw(mask_img)

    # Exact silhouette composition matching vanilla `tel_sstn4.tpc`
    # Lower structural roof parapet & catwalk deck (`y = 755..1024`)
    dr.rectangle([0, 932, s, s], fill=255)
    dr.rectangle([10, 748, 636, 768], fill=255)
    dr.rectangle([14, 788, 632, 800], fill=255)
    # Catwalk support stanchions & machinery housings along deck
    for sx, sw, sy in [(22, 16, 748), (64, 14, 748), (118, 22, 748), (156, 48, 646), (222, 12, 748), (272, 16, 748), (350, 14, 748), (442, 14, 748), (534, 14, 748), (610, 26, 712), (682, 48, 786), (762, 18, 742), (812, 18, 742), (866, 56, 650)]:
        dr.rectangle([sx, sy, sx + sw, 944], fill=255)
    # Stepped equipment modules along parapet
    dr.rectangle([10, 732, 118, 766], fill=255)
    dr.rectangle([28, 868, 126, 936], fill=255)
    dr.rectangle([332, 882, 444, 936], fill=255)
    dr.rectangle([626, 862, 774, 936], fill=255)
    dr.rectangle([768, 712, 866, 756], fill=255)

    # 1. Left tapered lattice communications tower (`x = 148..208, y = 36..654`)
    dr.polygon([(148, 42), (166, 42), (208, 652), (150, 652)], fill=255)
    # Cut interior triangular lattice windows inside tower for crisp silhouette!
    for y_a, y_b in [(82, 148), (160, 228), (242, 314), (328, 404), (418, 498), (512, 594)]:
        t_a = (y_a - 42) / 610.0
        t_b = (y_b - 42) / 610.0
        xr_a = int(162 + t_a * 40) - 6
        xr_b = int(162 + t_b * 40) - 6
        dr.polygon([(158, y_a), (xr_a, y_a), (xr_b, y_b), (158, y_b)], fill=0)
    # Tower crown dish platform
    dr.rectangle([138, 36, 174, 54], fill=255)
    dr.line([(154, 8), (154, 42)], fill=255, width=4)

    # 2. Mid-left secondary sensor cluster (`x = 228..324, y = 310..760`)
    dr.line([(244, 344), (244, 760)], fill=255, width=7)
    dr.line([(282, 312), (282, 760)], fill=255, width=7)
    dr.rectangle([232, 466, 274, 514], fill=255)
    dr.rectangle([264, 544, 304, 566], fill=255)
    dr.line([(226, 512), (308, 512)], fill=255, width=6)

    # 3. Tall central Republic subspace comm needle spire (`x = 616..636, y = 4..756`)
    dr.rectangle([622, 128, 638, 756], fill=255)
    dr.line([(628, 4), (628, 134)], fill=255, width=5)
    # Dish/relay crossbars on central spire
    dr.rectangle([606, 146, 638, 162], fill=255)
    dr.rectangle([612, 248, 638, 266], fill=255)
    dr.rectangle([608, 712, 654, 734], fill=255)
    # Angled buttress guy-struts at base of central spire
    dr.line([(562, 808), (618, 720)], fill=255, width=8)
    dr.line([(652, 722), (696, 808)], fill=255, width=7)

    # 4. Right sensor mast & cantilevered docking gantry (`x = 804..988, y = 306..944`)
    dr.line([(818, 306), (818, 742)], fill=255, width=6)
    dr.rectangle([806, 622, 868, 640], fill=255)
    dr.rectangle([806, 652, 868, 666], fill=255)
    dr.rectangle([806, 682, 868, 694], fill=255)
    dr.line([(916, 662), (982, 938)], fill=255, width=7)

    alpha = np.where(np.asarray(mask_img) >= 128, 255, 0).astype(np.uint8)
    # Shaded weathered Republic gunmetal alloy inside mask
    metal_rgb, metal_h = btt.make_metal_canvas(s, (96.0, 102.0, 110.0), seed=3401, vertical_brush=True, grain_amp=14.0, mottle_amp=18.0, warm_grime=0.16)
    # Add subtle edge bevel catch-light along mask silhouette
    dist_in = np.asarray(mask_img.filter(ImageFilter.GaussianBlur(radius=3.5)), dtype=np.float32) / 255.0
    metal_h = metal_h * 0.5 + dist_in * 0.5
    shaded, _, _ = btt.height_shade(metal_rgb, metal_h, bump_strength=16.0, ao_strength=0.45, edge_wear=0.22)
    shaded = _dilate_punchthrough_rgb(shaded, alpha, passes=3)
    return _save_png("tel_sstn4", shaded, alpha, max_rgb=200.0)


def build_tel_stsf() -> Path:
    """1024x1024 seamlessly tiling punchthrough Citadel undercarriage girder & conduit lattice."""
    s = 1024
    rng = np.random.default_rng(3801)
    mask_img = Image.new("L", (s, s), 0)
    h_img = Image.new("L", (s, s), 0)
    dr_m = ImageDraw.Draw(mask_img)
    dr_h = ImageDraw.Draw(h_img)

    # 3 depth tiers of orthogonal structural beams, conduits & junction nodes (seamlessly wrapping!)
    def draw_wrap_rect(x0: int, y0: int, x1: int, y1: int, elev: int) -> None:
        for ox in (-s, 0, s):
            for oy in (-s, 0, s):
                rx0, ry0, rx1, ry1 = x0 + ox, y0 + oy, x1 + ox, y1 + oy
                if rx1 < 0 or rx0 >= s or ry1 < 0 or ry0 >= s:
                    continue
                dr_m.rectangle([rx0, ry0, rx1, ry1], fill=255)
                dr_h.rectangle([rx0, ry0, rx1, ry1], fill=elev)

    # Tier 1 (deep recessed thin conduit pipes)
    for _ in range(54):
        if rng.random() < 0.5:
            y = int(rng.integers(0, s))
            w = int(rng.integers(4, 9))
            draw_wrap_rect(0, y, s, y + w, 92)
        else:
            x = int(rng.integers(0, s))
            w = int(rng.integers(4, 9))
            draw_wrap_rect(x, 0, x + w, s, 92)

    # Tier 2 (mid-level structural I-beams + bolted junction boxes)
    for pos in np.linspace(0, s, 12, endpoint=False):
        jit_y = int((pos + rng.integers(-14, 15)) % s)
        jit_x = int((pos + rng.integers(-14, 15)) % s)
        bw = int(rng.integers(10, 18))
        draw_wrap_rect(0, jit_y, s, jit_y + bw, 156)
        draw_wrap_rect(jit_x, 0, jit_x + bw, s, 156)

    # Tier 3 (heavy primary load-bearing girders + reactor/utility platforms)
    for pos in [64, 240, 496, 720, 912]:
        draw_wrap_rect(0, pos, s, pos + 22, 218)
        draw_wrap_rect(pos, 0, pos + 22, s, 218)
    for _ in range(42):
        bx = int(rng.integers(0, s))
        by = int(rng.integers(0, s))
        bw = int(rng.integers(24, 64))
        bh = int(rng.integers(24, 64))
        draw_wrap_rect(bx, by, bx + bw, by + bh, int(rng.integers(175, 240)))

    alpha = np.where(np.asarray(mask_img) >= 128, 255, 0).astype(np.uint8)
    elev_f = np.asarray(h_img, dtype=np.float32) / 255.0

    # Shaded dark weathered Republic structural steel (deeper tiers darker -> genuine parallax depth!)
    metal_rgb, metal_h = btt.make_metal_canvas(s, (78.0, 84.0, 92.0), seed=3809, vertical_brush=False, grain_amp=13.0, mottle_amp=16.0, warm_grime=0.16)
    depth_tint = 0.42 + 0.68 * elev_f
    rgb = metal_rgb * depth_tint[:, :, None]
    h = metal_h * 0.35 + elev_f * 0.65
    shaded, _, _ = btt.height_shade(rgb, h, bump_strength=18.0, ao_strength=0.50, edge_wear=0.22)
    shaded = _dilate_punchthrough_rgb(shaded, alpha, passes=3)
    return _save_png("tel_stsf", shaded, alpha, max_rgb=195.0)


# ============================================================================
# 5. Darth Nihilus's Shattered *Ravager* (`tel_rav.png`, 1024x1024 RGBA)
# ============================================================================

def build_tel_rav() -> Path:
    """
    1024x1024 sculpted, battle-shattered silhouette of Darth Nihilus's Centurion-class
    battlecruiser *The Ravager* + escorting Sith Interceptor wing for `221tel` / `222tel`.
    Strictly matches vanilla `tel_rav.tpc` opaque bounding box (`x=[0.02..0.96], y=[0.06..0.46]`)
    with razor-sharp longitudinal terraced armor, exposed dark midships skeletal ribs,
    spiky command tower, top-lit starlight steel edges, and copper-crimson red-alert underglow!
    """
    s = 1024
    mask_img = Image.new("L", (s, s), 0)
    dr = ImageDraw.Draw(mask_img)

    # 1. Exact sleek, jagged dagger silhouette of the shattered Centurion-class *Ravager*
    # Upper needle prow prong + stepped terraced dorsal hull + ragged aft stern
    hull_main = [
        (20, 130), (42, 122), (48, 118), (118, 112), (242, 104), (336, 102), (364, 116),
        (438, 116), (486, 108), (546, 106), (660, 104), (700, 100), (748, 108),
        (878, 102), (944, 104), (976, 118), (968, 136), (974, 148), (964, 162),
        (970, 178), (956, 198), (924, 240), (836, 266), (812, 272), (792, 264),
        (736, 250), (598, 236), (486, 224), (344, 204), (256, 194), (246, 184),
        (366, 180), (424, 176), (324, 166), (176, 158), (82, 148), (28, 138),
    ]
    dr.polygon(hull_main, fill=255)

    # Secondary shattered needle-prow spear jutting just above main bow tip
    dr.polygon([(46, 116), (186, 108), (242, 118), (114, 126)], fill=255)

    # Shattered jagged ventral keel prong extending forward under the bow (`x=242..510`)
    ventral_prong = [
        (246, 184), (392, 180), (512, 208), (496, 226), (364, 208), (254, 196),
    ]
    dr.polygon(ventral_prong, fill=255)

    # Spiky terraced aft Centurion command bridge superstructure (`x=736..896, y=58..112`)
    bridge_base = [(746, 112), (754, 86), (784, 72), (836, 68), (874, 84), (892, 106)]
    dr.polygon(bridge_base, fill=255)
    # Angular dorsal bridge crest + forward sensor needle + aft comms fin
    dr.polygon([(816, 58), (848, 60), (866, 80), (828, 78)], fill=255)
    dr.polygon([(756, 64), (772, 86), (762, 92), (752, 74)], fill=255)
    dr.line([(762, 76), (732, 74)], fill=255, width=4)
    dr.line([(816, 58), (842, 56)], fill=255, width=3)

    # 4 sleek escorting Sith Interceptors (twin swept solar-wing profiles below the hull)
    for fx, fy, sc in [(522, 366, 1.05), (504, 384, 0.90), (456, 418, 1.00), (508, 454, 0.88)]:
        # Fuselage + swept crescent wings
        wing_u = [
            (fx - int(22 * sc), fy + int(3 * sc)),
            (fx - int(2 * sc),  fy - int(4 * sc)),
            (fx + int(22 * sc), fy - int(11 * sc)),
            (fx + int(10 * sc), fy - int(1 * sc)),
        ]
        wing_l = [
            (fx - int(18 * sc), fy + int(5 * sc)),
            (fx + int(6 * sc),  fy + int(1 * sc)),
            (fx + int(18 * sc), fy + int(9 * sc)),
            (fx - int(6 * sc),  fy + int(8 * sc)),
        ]
        dr.polygon(wing_u, fill=255)
        dr.polygon(wing_l, fill=255)

    alpha = np.where(np.asarray(mask_img) >= 128, 255, 0).astype(np.uint8)

    # 2. Build a true sculpted 1024x1024 relief heightmap (`h`) of longitudinal armored hull strakes,
    #    deep recessed gun trenches, exposed midships skeletal ribs, and terraced bridge armor!
    yy, xx = np.mgrid[0:s, 0:s].astype(np.float32) / s
    h = np.full((s, s), 0.42, dtype=np.float32)
    h += (btt.periodic_noise(s, 922, 8.0, 140.0, 1.4) - 0.5) * 0.14
    h += (btt.periodic_noise(s, 925, 28.0, 260.0, 1.2) - 0.5) * 0.08

    # Raised longitudinal terraced armor strakes running bow-to-stern (authentic Centurion silhouette!)
    strakes = [
        # (y0, y1, x0, x1, delta_h)
        (0.108, 0.124, 0.06, 0.34, +0.26),  # forward dorsal prow spine
        (0.112, 0.130, 0.48, 0.72, +0.28),  # mid-dorsal armor belt
        (0.118, 0.134, 0.72, 0.94, +0.24),  # aft dorsal superstructure flange
        (0.136, 0.150, 0.12, 0.54, +0.18),  # mid-bow outer rib
        (0.150, 0.166, 0.06, 0.56, +0.22),  # primary horizontal equatorial hull ridge
        (0.156, 0.172, 0.71, 0.94, +0.22),  # aft equatorial armor strake
        (0.184, 0.200, 0.26, 0.54, +0.16),  # ventral keel armor ridge
        (0.184, 0.214, 0.68, 0.91, +0.14),  # aft ventral hull bulge
        (0.068, 0.094, 0.76, 0.87, +0.30),  # command bridge armored tower
    ]
    for y0, y1, x0, x1, dh_v in strakes:
        btt.carve_rect_bevel(h, x0, y0, x1, y1, delta=dh_v, bevel_px=4)

    # Deep shadowed recessed equatorial trench & shattered midships ribcage (`x=0.55..0.71, y=0.126..0.194`)
    btt.carve_rect_bevel(h, 0.20, 0.130, 0.55, 0.146, delta=-0.24, bevel_px=3)
    btt.carve_rect_bevel(h, 0.555, 0.126, 0.708, 0.194, delta=-0.36, bevel_px=3)
    # Vertical exposed skeletal hull ribs spanning the shattered midships bay!
    for rx in np.linspace(0.568, 0.696, 8):
        btt.carve_rect_bevel(h, float(rx) - 0.004, 0.128, float(rx) + 0.004, 0.192, delta=+0.26, bevel_px=2)
    # Two horizontal fractured deck girders across the exposed ribcage
    for ry in (0.148, 0.172):
        btt.carve_rect_bevel(h, 0.558, ry - 0.003, 0.705, ry + 0.003, delta=+0.18, bevel_px=1)

    # Deep shadowed aft hangar & stern engine trench
    btt.carve_rect_bevel(h, 0.71, 0.140, 0.95, 0.154, delta=-0.26, bevel_px=3)
    btt.carve_rect_bevel(h, 0.74, 0.205, 0.89, 0.236, delta=-0.24, bevel_px=3)

    # Fine longitudinal & bulkhead armor seams (subtle irregular spacing, never uniform checkerboard!)
    for ly in (0.114, 0.128, 0.144, 0.160, 0.178, 0.198, 0.220):
        btt.carve_hline(h, ly, width_px=3, depth=0.14)
    for lx in (0.16, 0.26, 0.34, 0.44, 0.55, 0.71, 0.80, 0.88):
        btt.carve_vline(h, lx, width_px=3, depth=0.12, y0_f=0.06, y1_f=0.27)

    # 3. High-contrast obsidian-steel + copper-crimson red-alert battlecruiser albedo
    scars_n = btt.periodic_noise(s, 928, 18.0, 240.0, 1.3)
    hull_var = btt.periodic_noise(s, 931, 6.0, 90.0, 1.4)

    dorsal_t = np.clip((0.148 - yy) / 0.065, 0.0, 1.0)
    ventral_t = np.clip((yy - 0.138) / 0.095, 0.0, 1.0)

    # Deep obsidian-charcoal core armor -> cold starlight slate-steel dorsal bevels -> warm copper-rust ventral underglow
    base_rgb = (
        np.array([26.0, 22.0, 24.0], dtype=np.float32)[None, None, :] * (0.65 + 0.65 * hull_var[:, :, None])
        + np.array([76.0, 82.0, 94.0], dtype=np.float32)[None, None, :] * (dorsal_t * (0.55 + 0.45 * scars_n))[:, :, None]
        + np.array([138.0, 74.0, 52.0], dtype=np.float32)[None, None, :] * (ventral_t * (0.52 + 0.48 * scars_n))[:, :, None]
    )

    # Darken recessed midships ribcage interior & scarred shadow belts dramatically for 3D depth!
    in_breach = ((xx >= 0.555) & (xx <= 0.708) & (yy >= 0.126) & (yy <= 0.194)).astype(np.float32)
    base_rgb *= (1.0 - in_breach[:, :, None] * 0.62)

    # Apply true directional heightmap shading (crisp top-lit steel bevel highlights + deep black crevice AO!)
    rgb, _, _ = btt.height_shade(base_rgb, h, bump_strength=32.0, ao_strength=0.68, edge_wear=0.28, grime_drips=0.14, drip_seed=935)

    # Subtle glowing crimson-amber deck fires & fractured hull breach embers inside recessed trenches
    ember_mask = (
        in_breach * np.clip((scars_n - 0.56) * 3.2, 0.0, 1.0) * 0.75
        + np.exp(-(((xx - 0.31) / 0.05) ** 2 + ((yy - 0.140) / 0.008) ** 2)) * np.clip((scars_n - 0.45) * 2.5, 0.0, 1.0) * 0.65
        + np.exp(-(((xx - 0.79) / 0.03) ** 2 + ((yy - 0.084) / 0.006) ** 2)) * 0.55
    )
    rgb += np.array([192.0, 82.0, 38.0], dtype=np.float32)[None, None, :] * ember_mask[:, :, None]

    # Sharp metallic Sith Interceptor shading with dorsal starlight glint & subtle crimson engine tip
    fighter_zone = (yy > 0.32).astype(np.float32)
    f_dorsal = np.clip(1.0 - np.abs(((yy * s) % 32.0) - 10.0) / 14.0, 0.35, 1.0)
    f_col = np.array([116.0, 114.0, 122.0], dtype=np.float32)[None, None, :] * (0.68 + 0.42 * f_dorsal[:, :, None])
    rgb = rgb * (1.0 - fighter_zone[:, :, None]) + f_col * fighter_zone[:, :, None]

    rgb = _dilate_punchthrough_rgb(rgb, alpha, passes=3)
    return _save_png("tel_rav", rgb, alpha, max_rgb=204.0)


# ============================================================================
# 6. Clean Anti-Reflective Orbital Viewport Glass (`tel_wn03.png`, 512x512 RGBA)
# ============================================================================

def build_tel_wn03() -> Path:
    """
    512x512 clean optical transparisteel viewport glass (`blending additive`).
    Replaces noisy, grainy 256px 2004 blue smear with subtle beveled rim reflections and a
    whisper-clean diagonal optical sheen so the 4K Telos skybox & skyline shine razor-sharp!
    """
    s = 512
    yy, xx = np.mgrid[0:s, 0:s].astype(np.float32) / (s - 1)

    # Whisper-subtle cool-cyan optical glass sheen + delicate diagonal specular highlight
    diag = np.exp(-(((xx * 0.82 + yy * 0.58) - 0.62) / 0.28) ** 2)
    diag2 = np.exp(-(((xx * 0.82 + yy * 0.58) - 0.96) / 0.14) ** 2) * 0.45
    sheen = 0.22 + 0.48 * diag + diag2

    # Crisp thin structural gasket edge reflection along top, bottom, and side window seals
    edge_x = np.maximum(np.exp(-((xx) / 0.016) ** 2), np.exp(-((1.0 - xx) / 0.016) ** 2))
    edge_y = np.maximum(np.exp(-((yy) / 0.018) ** 2), np.exp(-((1.0 - yy) / 0.022) ** 2))
    sill_glint = np.exp(-((yy - 0.945) / 0.024) ** 2) * 0.55

    # Keep RGB intentionally low & ultra-clean because `TEL_Wn03` uses `blending additive`!
    rgb = np.zeros((s, s, 3), dtype=np.float32)
    rgb[:, :, 0] = 5.0 * sheen + 28.0 * np.maximum(edge_x, edge_y) + 18.0 * sill_glint
    rgb[:, :, 1] = 22.0 * sheen + 56.0 * np.maximum(edge_x, edge_y) + 46.0 * sill_glint
    rgb[:, :, 2] = 36.0 * sheen + 74.0 * np.maximum(edge_x, edge_y) + 60.0 * sill_glint

    # Match vanilla alpha range (~140..240)
    alpha = np.clip(145.0 + 40.0 * sheen + 65.0 * np.maximum(edge_x, edge_y), 120.0, 248.0).astype(np.uint8)
    return _save_png("tel_wn03", rgb, alpha, max_rgb=130.0)


# ============================================================================
# Entry Point
# ============================================================================

BUILDERS: list[tuple[str, Callable[[], Path]]] = [
    ("tel_sstn2", build_tel_sstn2),
    ("tel_sstn7", build_tel_sstn7),
    ("tel_bdrp", build_tel_bdrp),
    ("tel_sstn", build_tel_sstn),
    ("tel_sstn3", build_tel_sstn3),
    ("tel_sstn4", build_tel_sstn4),
    ("tel_sstn5", build_tel_sstn5),
    ("tel_sstn6", build_tel_sstn6),
    ("tel_stsf", build_tel_stsf),
    ("tel_rav", build_tel_rav),
    ("tel_wn03", build_tel_wn03),
]


def main() -> int:
    global OUT_DIR

    ap = argparse.ArgumentParser(
        description="Generate 1024x1024 clean-room Telos Citadel Station exterior skyline & backdrop overrides."
    )
    ap.add_argument(
        "--pack-dir",
        type=Path,
        default=None,
        help="Optional pack/ root directory (default: <repo>/pack)",
    )
    ap.add_argument("textures", nargs="*", help="Optional subset of texture names to generate")
    ns = ap.parse_args()
    if ns.pack_dir is not None:
        OUT_DIR = ns.pack_dir.resolve() / "textures" / "overrides"

    OUT_DIR.mkdir(parents=True, exist_ok=True)
    only = {a.strip().lower() for a in ns.textures if a.strip()}
    selected = [(n, fn) for (n, fn) in BUILDERS if not only or n in only]
    t0 = time.perf_counter()
    print(f"Generating {len(selected)} clean-room Telos exterior textures into {OUT_DIR}...")

    def _run(item: tuple[str, Callable[[], Path]]) -> tuple[str, Path, float]:
        name, fn = item
        ts = time.perf_counter()
        out = fn()
        return name, out, time.perf_counter() - ts

    with ThreadPoolExecutor(max_workers=6) as pool:
        for name, out, dt in pool.map(_run, selected):
            kb = out.stat().st_size / 1024.0
            print(f"  [OK] {name:12s} -> {out.name:16s} ({kb:7.1f} KB, {dt:.2f}s)")

    print(f"Done in {time.perf_counter() - t0:.2f}s.")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
