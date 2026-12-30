#!/usr/bin/env python3
"""
Clean-Room Lore-Accurate 3951 BBY Ebon Hawk Cockpit & Galaxy Map Computer Screens Overhaul.

Generates 1024x1024 (4x vanilla) Dynamic-class freighter CRT displays, dials, telemetry scopes,
and industrial bulkhead switchboards into `pack/textures/overrides/`:
  - `leh_scre01.png`  (2x2 Galaxy Map chamber & cockpit schematic/sensor monitors)
  - `leh_scre02.png`  (wraparound cockpit instruments, pilot/copilot dash, dials, sliders, scopes)
  - `leh_panel01.png` (4-tier brushed durasteel ship bulkhead hardware & rotary switchboards)

CRITICAL RULE:
  `leh_scre03` (the bottom-left Galaxy Map panel on `003EBOp` Object172) is strictly NOT
  overridden, preserving the actual retail Galaxy Map panel 100% intact.

100% clean-room procedural generation using NumPy + Pillow (zero retail pixels or assets).
"""
from __future__ import annotations

import argparse
import math
import sys
from pathlib import Path

import numpy as np
from PIL import Image, ImageDraw, ImageFilter

# Import our canon Aurebesh SDF glyph renderer from build_nar_shaddaa_assets.py
_TOOLS_DIR = Path(__file__).resolve().parent
if str(_TOOLS_DIR) not in sys.path:
    sys.path.insert(0, str(_TOOLS_DIR))
from build_nar_shaddaa_assets import render_aurebesh_text  # noqa: E402


# ---------------------------------------------------------------------------
# Color Palette (3951 BBY Dynamic-Class Freighter — Bloom-Safe Industrial CRT)
# ---------------------------------------------------------------------------
CHASSIS_DARK = (16, 20, 26)
CHASSIS_MID = (30, 38, 46)
CHASSIS_LIGHT = (54, 66, 78)
BEZEL_EDGE = (76, 92, 106)
BEZEL_SHADOW = (8, 10, 14)

CRT_BG_DEEP = (6, 22, 42)
CRT_BG_MID = (10, 40, 74)
CRT_GRID = (18, 76, 114)
CRT_CYAN = (48, 194, 224)
CRT_CYAN_BRIGHT = (118, 214, 228)
CRT_TEAL = (32, 168, 180)
CRT_COBALT_BG = (10, 20, 58)
CRT_COBALT_LINE = (54, 128, 222)
CRT_VIOLET_BG = (18, 16, 62)
CRT_VIOLET_GLOW = (116, 96, 218)

AMBER_DIM = (120, 72, 18)
AMBER_MID = (204, 134, 34)
AMBER_BRIGHT = (224, 174, 62)
RED_DIM = (118, 24, 18)
RED_BRIGHT = (212, 54, 34)
GREEN_DIM = (24, 102, 46)
GREEN_BRIGHT = (74, 206, 96)
IVORY = (206, 202, 186)
STEEL_BRIGHT = (152, 164, 174)


def _add_noise_grain(arr: np.ndarray, seed: int = 42, strength: float = 4.5) -> np.ndarray:
    rng = np.random.default_rng(seed)
    h, w, _ = arr.shape
    noise = rng.normal(0.0, strength, size=(h, w, 1)).astype(np.float32)
    # Brushed horizontal metal micro-streak
    h_streak = rng.normal(0.0, strength * 0.45, size=(h, 1, 1)).astype(np.float32)
    out = arr.astype(np.float32) + noise + h_streak
    return np.clip(out, 0, 222).astype(np.uint8)


def _stamp_aurebesh(
    img: Image.Image,
    text: str,
    box: tuple[int, int, int, int],
    color: tuple[int, int, int],
    glow: float = 0.35,
    stroke: float = 0.085,
) -> None:
    """Stamps crisp upright canon Aurebesh inside `box = (x0, y0, x1, y1)` onto RGBA/RGB `img`."""
    x0, y0, x1, y1 = box
    bw, bh = max(8, x1 - x0), max(6, y1 - y0)
    mask = render_aurebesh_text(bh, bw, text, 0.02, 0.98, 0.08, 0.92, stroke_frac=stroke)
    if glow > 0.0:
        m_img = Image.fromarray(np.clip(mask * 255.0, 0, 255).astype(np.uint8), mode="L")
        g_arr = np.asarray(m_img.filter(ImageFilter.GaussianBlur(radius=1.4)), dtype=np.float32) / 255.0
        alpha = np.clip(mask + g_arr * glow, 0.0, 1.0)
    else:
        alpha = mask
    crop = np.asarray(img.crop((x0, y0, x1, y1)), dtype=np.float32)
    col = np.array(color, dtype=np.float32)[None, None, :]
    blended = np.clip(crop * (1.0 - alpha[:, :, None] * 0.65) + col * alpha[:, :, None], 0, 222)
    img.paste(Image.fromarray(blended.astype(np.uint8), mode="RGB"), (x0, y0))


def _fill_crt_glass(
    img: Image.Image,
    box: tuple[int, int, int, int],
    bg_deep: tuple[int, int, int] = CRT_BG_DEEP,
    bg_mid: tuple[int, int, int] = CRT_BG_MID,
    grid_col: tuple[int, int, int] = CRT_GRID,
    grid_step: int = 24,
    scanline_strength: float = 0.14,
) -> None:
    """Draws a recessed radial-vignetted Star Wars CRT viewport with subtle grid & scanlines."""
    x0, y0, x1, y1 = box
    w, h = max(4, x1 - x0), max(4, y1 - y0)
    yy, xx = np.mgrid[0:h, 0:w].astype(np.float32)
    nx = (xx / max(1, w - 1)) * 2.0 - 1.0
    ny = (yy / max(1, h - 1)) * 2.0 - 1.0
    r2 = np.clip(nx * nx * 0.65 + ny * ny * 0.65, 0.0, 1.4)
    vig = np.exp(-r2 * 0.85)
    c0 = np.array(bg_deep, dtype=np.float32)[None, None, :]
    c1 = np.array(bg_mid, dtype=np.float32)[None, None, :]
    arr = c0 * (1.0 - vig[:, :, None]) + c1 * vig[:, :, None]

    # Subtle CRT engineering coordinate grid
    if grid_step >= 8:
        gx = (np.arange(w) % grid_step == 0)[None, :]
        gy = (np.arange(h) % grid_step == 0)[:, None]
        gmask = (gx | gy).astype(np.float32) * 0.42
        gc = np.array(grid_col, dtype=np.float32)[None, None, :]
        arr = arr * (1.0 - gmask[:, :, None]) + gc * gmask[:, :, None]

    # Fine horizontal CRT phosphor scanlines
    scan = 1.0 - scanline_strength * ((yy % 3.0) < 1.0).astype(np.float32)
    arr *= scan[:, :, None]

    # Soft inner bezel shadow around CRT perimeter
    edge_d = np.minimum(np.minimum(xx, w - 1 - xx), np.minimum(yy, h - 1 - yy))
    edge_shade = np.clip(edge_d / 7.0, 0.35, 1.0)
    arr *= edge_shade[:, :, None]

    img.paste(Image.fromarray(np.clip(arr, 0, 220).astype(np.uint8), mode="RGB"), (x0, y0))


def _draw_beveled_frame(
    dr: ImageDraw.ImageDraw,
    box: tuple[int, int, int, int],
    fill: tuple[int, int, int] | None = None,
    border: int = 3,
    hi: tuple[int, int, int] = BEZEL_EDGE,
    lo: tuple[int, int, int] = BEZEL_SHADOW,
) -> None:
    x0, y0, x1, y1 = box
    if fill is not None:
        dr.rectangle([x0, y0, x1, y1], fill=fill)
    for i in range(border):
        dr.line([(x0 + i, y0 + i), (x1 - i, y0 + i)], fill=hi)
        dr.line([(x0 + i, y0 + i), (x0 + i, y1 - i)], fill=hi)
        dr.line([(x0 + i, y1 - i), (x1 - i, y1 - i)], fill=lo)
        dr.line([(x1 - i, y0 + i), (x1 - i, y1 - i)], fill=lo)


def _draw_rotary_knob(
    dr: ImageDraw.ImageDraw,
    cx: int,
    cy: int,
    r: int,
    angle_deg: float = -40.0,
    ring_col: tuple[int, int, int] = (74, 84, 94),
    cap_col: tuple[int, int, int] = (28, 34, 40),
    tick_col: tuple[int, int, int] = AMBER_BRIGHT,
) -> None:
    dr.ellipse([cx - r - 2, cy - r - 2, cx + r + 2, cy + r + 2], fill=BEZEL_SHADOW)
    dr.ellipse([cx - r, cy - r, cx + r, cy + r], fill=ring_col, outline=(108, 120, 132), width=1)
    ir = max(2, int(r * 0.72))
    dr.ellipse([cx - ir, cy - ir, cx + ir, cy + ir], fill=cap_col, outline=(52, 60, 68), width=1)
    # Indicator pointer line
    rad = math.radians(angle_deg)
    px = cx + int(math.cos(rad) * (ir - 1))
    py = cy + int(math.sin(rad) * (ir - 1))
    dr.line([(cx, cy), (px, py)], fill=tick_col, width=max(1, r // 6))


def _draw_analog_gauge(
    dr: ImageDraw.ImageDraw,
    cx: int,
    cy: int,
    r: int,
    needle_deg: float = -35.0,
    accent: tuple[int, int, int] = AMBER_MID,
) -> None:
    """Draws a crisp recessed Star Wars analog flight dial (attitude/fuel/pressure gauge)."""
    dr.ellipse([cx - r - 2, cy - r - 2, cx + r + 2, cy + r + 2], fill=BEZEL_SHADOW)
    dr.ellipse([cx - r, cy - r, cx + r, cy + r], fill=(42, 48, 56), outline=(88, 100, 112), width=2)
    ir = max(3, r - 4)
    dr.ellipse([cx - ir, cy - ir, cx + ir, cy + ir], fill=(16, 18, 24), outline=accent, width=1)
    # Tick marks around upper 240° arc
    for a in range(-210, 35, 30):
        rad = math.radians(a)
        x0 = cx + int(math.cos(rad) * (ir - 1))
        y0 = cy + int(math.sin(rad) * (ir - 1))
        x1 = cx + int(math.cos(rad) * max(2, ir - 5))
        y1 = cy + int(math.sin(rad) * max(2, ir - 5))
        col = RED_BRIGHT if a >= 0 else IVORY
        dr.line([(x0, y0), (x1, y1)], fill=col, width=1)
    # Needle
    nrad = math.radians(needle_deg)
    nx = cx + int(math.cos(nrad) * max(2, ir - 3))
    ny = cy + int(math.sin(nrad) * max(2, ir - 3))
    dr.line([(cx, cy), (nx, ny)], fill=AMBER_BRIGHT, width=max(1, r // 8))
    dr.ellipse([cx - 2, cy - 2, cx + 2, cy + 2], fill=STEEL_BRIGHT)


def _draw_lit_button(
    dr: ImageDraw.ImageDraw,
    box: tuple[int, int, int, int],
    color: tuple[int, int, int],
    lit: bool = True,
    split_bar: bool = False,
) -> None:
    x0, y0, x1, y1 = box
    dr.rectangle([x0 - 1, y0 - 1, x1 + 1, y1 + 1], fill=BEZEL_SHADOW)
    dr.rectangle([x0, y0, x1, y1], fill=(38, 44, 52))
    ix0, iy0, ix1, iy1 = x0 + 2, y0 + 2, x1 - 2, y1 - 2
    if ix1 > ix0 and iy1 > iy0:
        c_base = color if lit else tuple(max(12, v // 4) for v in color)
        dr.rectangle([ix0, iy0, ix1, iy1], fill=c_base)
        if lit and (ix1 - ix0) >= 4 and (iy1 - iy0) >= 4:
            c_hi = tuple(min(220, int(v * 1.18 + 18)) for v in c_base)
            dr.rectangle([ix0 + 1, iy0 + 1, ix1 - 1, (iy0 + iy1) // 2], fill=c_hi)
        if split_bar:
            my = (iy0 + iy1) // 2
            dr.line([(ix0, my), (ix1, my)], fill=(20, 24, 30), width=1)


def _draw_toggle_lever(dr: ImageDraw.ImageDraw, box: tuple[int, int, int, int], up: bool = True) -> None:
    x0, y0, x1, y1 = box
    dr.rectangle([x0, y0, x1, y1], fill=(22, 26, 32), outline=(72, 82, 92), width=1)
    mx = (x0 + x1) // 2
    slot_w = max(2, (x1 - x0) // 4)
    dr.rectangle([mx - slot_w, y0 + 3, mx + slot_w, y1 - 3], fill=(8, 10, 14))
    hy = y0 + (y1 - y0) // 3 if up else y1 - (y1 - y0) // 3
    cap_h = max(3, (y1 - y0) // 5)
    dr.rectangle([x0 + 2, hy - cap_h, x1 - 2, hy + cap_h], fill=IVORY, outline=(96, 102, 108), width=1)


def _draw_ebon_hawk_aft_schematic(
    dr: ImageDraw.ImageDraw,
    cx: int,
    cy: int,
    scale: float,
    col_main: tuple[int, int, int] = CRT_CYAN,
    col_hi: tuple[int, int, int] = CRT_CYAN_BRIGHT,
    col_accent: tuple[int, int, int] = AMBER_BRIGHT,
) -> None:
    """Draws a crisp orthographic aft/ventral Dynamic-class Ebon Hawk vector wireframe."""
    def p(dx: float, dy: float) -> tuple[int, int]:
        return (int(cx + dx * scale), int(cy + dy * scale))

    # Main hull saucer silhouette
    hull = [
        p(-1.00, -0.04), p(-0.84, -0.14), p(-0.56, -0.18), p(-0.26, -0.32),
        p(-0.10, -0.42), p(0.10, -0.42), p(0.26, -0.32), p(0.56, -0.18),
        p(0.84, -0.14), p(1.00, -0.04), p(0.96, 0.08), p(0.68, 0.16),
        p(0.32, 0.22), p(-0.32, 0.22), p(-0.68, 0.16), p(-0.96, 0.08),
    ]
    dr.polygon(hull, fill=(14, 72, 118), outline=col_hi)
    # Upper dorsal spine & sensor crown
    dr.polygon([p(-0.18, -0.32), p(-0.06, -0.50), p(0.06, -0.50), p(0.18, -0.32)], fill=(20, 96, 148), outline=col_hi)
    # Horizontal hull rib lines
    for ry in (-0.12, 0.0, 0.10):
        hw = 0.88 if abs(ry) < 0.05 else 0.62
        dr.line([p(-hw, ry), p(hw, ry)], fill=col_main, width=max(1, int(scale * 0.015)))
    # Twin iconic circular Dynamic-class main sublight thruster nozzles
    for sx in (-0.30, 0.30):
        tx, ty = p(sx, 0.02)
        tr = max(4, int(scale * 0.15))
        dr.ellipse([tx - tr, ty - tr, tx + tr, ty + tr], fill=(10, 46, 86), outline=col_hi, width=max(2, int(scale * 0.022)))
        ir = max(2, int(tr * 0.56))
        dr.ellipse([tx - ir, ty - ir, tx + ir, ty + ir], fill=(42, 152, 198), outline=col_hi, width=1)
        # Engine center crosshair
        dr.line([(tx - tr, ty), (tx + tr, ty)], fill=col_main, width=1)
        dr.line([(tx, ty - tr), (tx, ty + tr)], fill=col_main, width=1)
    # Outboard auxiliary maneuvering thrusters
    for sx in (-0.64, 0.64):
        tx, ty = p(sx, 0.01)
        tr = max(2, int(scale * 0.075))
        dr.ellipse([tx - tr, ty - tr, tx + tr, ty + tr], fill=(18, 92, 138), outline=col_accent, width=1)
    # Twin ventral landing gear struts + pads
    for sx in (-0.54, 0.54):
        dr.line([p(sx, 0.16), p(sx * 1.04, 0.42)], fill=col_hi, width=max(2, int(scale * 0.022)))
        dr.rectangle([*p(sx * 1.04 - 0.09, 0.40), *p(sx * 1.04 + 0.09, 0.46)], fill=col_main, outline=col_hi)
    # Central ventral turret blister
    dr.ellipse([*p(-0.12, 0.18), *p(0.12, 0.32)], fill=(18, 86, 134), outline=col_hi)


def _draw_ebon_hawk_top_schematic(
    dr: ImageDraw.ImageDraw,
    cx: int,
    cy: int,
    scale: float,
    col_main: tuple[int, int, int] = CRT_CYAN,
    col_hi: tuple[int, int, int] = CRT_CYAN_BRIGHT,
    col_accent: tuple[int, int, int] = AMBER_BRIGHT,
) -> None:
    """Draws the iconic top-down plan schematic of the Dynamic-class Ebon Hawk (nose UP)."""
    def p(dx: float, dy: float) -> tuple[int, int]:
        return (int(cx + dx * scale), int(cy + dy * scale))

    lw = max(1, int(scale * 0.018))
    # Aft semicircular engine ring & engineering deck
    dr.pieslice([*p(-0.82, -0.44), *p(0.82, 0.88)], start=0, end=180, fill=(14, 68, 114), outline=col_hi, width=lw)
    dr.pieslice([*p(-0.62, -0.24), *p(0.62, 0.68)], start=0, end=180, fill=(10, 48, 86), outline=col_main, width=1)

    # Port & starboard forward cargo/sensor pods + mandibles
    port_wing = [
        p(-0.82, 0.22), p(-0.84, -0.34), p(-0.60, -0.68), p(-0.42, -0.68),
        p(-0.42, -0.22), p(-0.22, -0.22), p(-0.22, 0.34),
    ]
    stbd_wing = [
        p(0.82, 0.22), p(0.84, -0.34), p(0.60, -0.68), p(0.42, -0.68),
        p(0.42, -0.22), p(0.22, -0.22), p(0.22, 0.34),
    ]
    dr.polygon(port_wing, fill=(16, 76, 126), outline=col_hi)
    dr.polygon(stbd_wing, fill=(16, 76, 126), outline=col_hi)

    # Central forward cockpit corridor & pointed nose cone (classic KOTOR Ebon Hawk spine)
    nose = [
        p(-0.18, 0.82), p(-0.24, 0.22), p(-0.16, -0.78), p(-0.08, -0.94),
        p(0.08, -0.94), p(0.16, -0.78), p(0.24, 0.22), p(0.18, 0.82),
    ]
    dr.polygon(nose, fill=(22, 92, 144), outline=col_hi)
    # Cross-corridor docking rings (port & starboard airlocks)
    dr.rectangle([*p(-0.88, -0.08), *p(0.88, 0.14)], fill=(18, 84, 134), outline=col_hi, width=lw)

    # Internal bulkhead frame lines
    dr.line([p(0.0, -0.90), p(0.0, 0.84)], fill=col_main, width=1)
    for dy in (-0.52, -0.24, 0.34, 0.56):
        dr.line([p(-0.15, dy), p(0.15, dy)], fill=col_main, width=1)
    for sx in (-0.64, 0.64):
        dr.line([p(sx, -0.58), p(sx, 0.24)], fill=col_main, width=1)

    # Central circular dorsal turret well & boarding ladder hub
    dr.ellipse([*p(-0.24, -0.18), *p(0.24, 0.30)], fill=(12, 54, 96), outline=col_hi, width=lw)
    dr.ellipse([*p(-0.12, -0.06), *p(0.12, 0.18)], fill=(30, 128, 174), outline=col_accent, width=1)

    # Cockpit viewport visor notch at top of nose
    dr.polygon([p(-0.11, -0.84), p(0.11, -0.84), p(0.08, -0.70), p(-0.08, -0.70)], fill=(48, 182, 214), outline=col_hi)

    # Quad aft sublight exhaust vents
    for sx in (-0.34, -0.14, 0.14, 0.34):
        dr.rectangle([*p(sx - 0.06, 0.78), *p(sx + 0.06, 0.88)], fill=col_accent, outline=col_hi)


def _draw_deflector_core_schematic(
    dr: ImageDraw.ImageDraw,
    cx: int,
    cy: int,
    r: int,
) -> None:
    """Draws the Ebon Hawk engineering core / deflector shield radial blueprint (Q1 top-right)."""
    # Concentric deflector shield & bulkhead rings
    for frac, col, w in [
        (1.00, CRT_GRID, 1),
        (0.88, CRT_CYAN, 2),
        (0.68, CRT_TEAL, 2),
        (0.46, CRT_CYAN_BRIGHT, 2),
        (0.24, AMBER_BRIGHT, 2),
    ]:
        rr = int(r * frac)
        dr.ellipse([cx - rr, cy - rr, cx + rr, cy + rr], outline=col, width=w)
    # 4 quadrant deflector arc bars (Fore/Aft/Port/Stbd)
    for start, end, col in [
        (-130, -50, CRT_CYAN_BRIGHT),
        (50, 130, CRT_CYAN_BRIGHT),
        (140, 220, CRT_TEAL),
        (-40, 40, AMBER_MID),
    ]:
        rr = int(r * 0.94)
        dr.arc([cx - rr, cy - rr, cx + rr, cy + rr], start=start, end=end, fill=col, width=6)
    # Radial structural spokes & conduit bus lines
    for deg in range(0, 360, 45):
        rad = math.radians(deg)
        x0 = cx + int(math.cos(rad) * r * 0.24)
        y0 = cy + int(math.sin(rad) * r * 0.24)
        x1 = cx + int(math.cos(rad) * r * 0.88)
        y1 = cy + int(math.sin(rad) * r * 0.88)
        dr.line([(x0, y0), (x1, y1)], fill=CRT_GRID, width=2)
    # Turret ring interior nodes & diagonal conduit traces
    for deg in (35, 145, 215, 325):
        rad = math.radians(deg)
        nx = cx + int(math.cos(rad) * r * 0.56)
        ny = cy + int(math.sin(rad) * r * 0.56)
        dr.rectangle([nx - 8, ny - 8, nx + 8, ny + 8], fill=(16, 86, 128), outline=CRT_CYAN_BRIGHT, width=2)
    # Center reactor core glow ring
    cr = int(r * 0.14)
    dr.ellipse([cx - cr, cy - cr, cx + cr, cy + cr], fill=(32, 132, 168), outline=CRT_CYAN_BRIGHT, width=2)


def _draw_astrogation_scope(
    dr: ImageDraw.ImageDraw,
    box: tuple[int, int, int, int],
) -> None:
    """Draws a crisp KOTOR astrogation / long-range sensor scope (Q3 bottom-right)."""
    x0, y0, x1, y1 = box
    w, h = x1 - x0, y1 - y0
    cx, cy = x0 + int(w * 0.44), y0 + int(h * 0.52)
    r = int(min(w, h) * 0.42)
    # Concentric sensor range circles
    for frac, col, width in [(1.0, CRT_CYAN, 2), (0.72, CRT_TEAL, 2), (0.44, CRT_CYAN_BRIGHT, 2), (0.18, CRT_TEAL, 1)]:
        rr = int(r * frac)
        dr.ellipse([cx - rr, cy - rr, cx + rr, cy + rr], outline=col, width=width)
    # Galactic latitude hyperbolic grid arcs
    for off in (-int(r * 0.52), 0, int(r * 0.52)):
        dr.arc([x0 + 14, cy + off - int(r * 0.85), x1 - 44, cy + off + int(r * 0.85)], start=195, end=345, fill=CRT_GRID, width=2)
    # Precision crosshair + degree ticks
    dr.line([(x0 + 18, cy), (x1 - 24, cy)], fill=CRT_TEAL, width=2)
    dr.line([(cx, y0 + 20), (cx, y1 - 20)], fill=CRT_TEAL, width=2)
    for t in range(-6, 7):
        if t == 0:
            continue
        tx = cx + int(t * r * 0.14)
        ty = cy + int(t * r * 0.14)
        dr.line([(tx, cy - 5), (tx, cy + 5)], fill=CRT_CYAN, width=1)
        dr.line([(cx - 5, ty), (cx + 5, ty)], fill=CRT_CYAN, width=1)
    # Plotted hyperspace jump vector + amber waypoint diamonds
    pts = [(cx - int(r * 0.62), cy + int(r * 0.34)), (cx - int(r * 0.12), cy - int(r * 0.16)), (cx + int(r * 0.48), cy - int(r * 0.44))]
    dr.line(pts, fill=AMBER_MID, width=2)
    for wx, wy in pts:
        dr.polygon([(wx, wy - 7), (wx + 7, wy), (wx, wy + 7), (wx - 7, wy)], fill=AMBER_BRIGHT, outline=IVORY)
    # Upper-right sensor band telemetry waterfall
    wx0, wy0, wx1, wy1 = x1 - 92, y0 + 38, x1 - 14, y0 + 190
    dr.rectangle([wx0, wy0, wx1, wy1], fill=(8, 30, 56), outline=CRT_TEAL, width=1)
    for col_i in range(4):
        bx = wx0 + 8 + col_i * 18
        for seg_i in range(11):
            by = wy0 + 8 + seg_i * 13
            active = ((col_i * 5 + seg_i * 3) % 7) > 1
            col = CRT_CYAN_BRIGHT if (seg_i < 3 and active) else (CRT_TEAL if active else (14, 48, 78))
            dr.rectangle([bx, by, bx + 12, by + 8], fill=col)
    # Bottom-right spectral frequency bar histogram
    hx0, hy0, hx1, hy1 = x1 - 134, y1 - 102, x1 - 14, y1 - 16
    dr.rectangle([hx0, hy0, hx1, hy1], fill=(8, 28, 52), outline=CRT_TEAL, width=1)
    heights = [14, 24, 18, 38, 54, 32, 68, 46, 28, 60, 40, 22, 34, 16]
    for i, bh in enumerate(heights):
        bx = hx0 + 6 + i * 8
        col = AMBER_BRIGHT if bh > 56 else CRT_CYAN
        dr.rectangle([bx, hy1 - 4 - bh, bx + 5, hy1 - 4], fill=col)


# ---------------------------------------------------------------------------
# 1. leh_scre01.png (1024x1024) — 2x2 Main Ebon Hawk Galaxy Map / Nav Monitors
# ---------------------------------------------------------------------------

def build_leh_scre01(out_path: Path) -> None:
    S = 1024
    img = Image.new("RGB", (S, S), CHASSIS_DARK)
    dr = ImageDraw.Draw(img)

    # Subtle metallic chassis panel separation between the 4 monitor quadrants
    for qx in (0, 512):
        for qy in (0, 512):
            _draw_beveled_frame(dr, (qx + 2, qy + 2, qx + 509, qy + 509), fill=CHASSIS_MID, border=3)
            # Top & bottom recessed control strips
            dr.rectangle([qx + 10, qy + 8, qx + 502, qy + 46], fill=(20, 25, 32), outline=(46, 54, 64))
            dr.rectangle([qx + 10, qy + 462, qx + 502, qy + 502], fill=(20, 25, 32), outline=(46, 54, 64))

    # --- Quadrant 0 (Top-Left: Aft Sublight Engines & Reactor Telemetry) ---
    q0_crt = (20, 54, 486, 448)
    _draw_beveled_frame(dr, (14, 48, 492, 454), fill=BEZEL_SHADOW, border=3)
    _fill_crt_glass(img, q0_crt, grid_step=26)
    dr = ImageDraw.Draw(img)
    dr.rectangle([28, 62, 478, 440], outline=CRT_CYAN, width=2)
    _stamp_aurebesh(img, "EBON HAWK • SUBLIGHT", (38, 68, 368, 90), CRT_CYAN_BRIGHT, glow=0.30)
    _stamp_aurebesh(img, "MK III", (392, 68, 470, 90), AMBER_BRIGHT, glow=0.25)
    dr = ImageDraw.Draw(img)
    _draw_ebon_hawk_aft_schematic(dr, 252, 170, 142.0)

    # Routing trace lines from twin engine nacelles to reactor stacks
    dr.line([(209, 196), (209, 256), (112, 256), (112, 286)], fill=CRT_TEAL, width=2)
    dr.line([(295, 196), (295, 256), (394, 256), (394, 286)], fill=CRT_TEAL, width=2)
    dr.line([(252, 212), (252, 294)], fill=CRT_CYAN, width=2)

    # Left & Right segmented vertical reactor column banks
    for bx_base, levels in [(44, [10, 12, 9]), (358, [11, 10, 12])]:
        dr.rectangle([bx_base - 4, 278, bx_base + 100, 430], fill=(8, 30, 56), outline=CRT_TEAL, width=1)
        for ci, lv in enumerate(levels):
            cx_b = bx_base + 4 + ci * 32
            for si in range(13):
                sy = 418 - si * 10
                if si < lv:
                    col = AMBER_BRIGHT if si >= 10 else (CRT_CYAN_BRIGHT if si >= 7 else CRT_TEAL)
                else:
                    col = (14, 46, 76)
                dr.rectangle([cx_b, sy, cx_b + 22, sy + 7], fill=col)

    # Center 3 horizontal telemetry status bars
    for i, (lbl, fill_frac, col) in enumerate([
        ("REACTOR", 0.84, CRT_CYAN_BRIGHT),
        ("THRUST", 0.72, CRT_TEAL),
        ("HYPER", 0.92, AMBER_BRIGHT),
    ]):
        ry = 304 + i * 42
        dr.rectangle([168, ry, 336, ry + 32], fill=(8, 32, 60), outline=CRT_CYAN, width=2)
        fw = int(156 * fill_frac)
        dr.rectangle([174, ry + 18, 174 + fw, ry + 26], fill=col)
        _stamp_aurebesh(img, lbl, (174, ry + 3, 280, ry + 16), IVORY, glow=0.15)
    dr = ImageDraw.Draw(img)

    # Q0 Hardware top & bottom buttons/dials (aligned 1:1 with vanilla bevels)
    _draw_lit_button(dr, (46, 14, 76, 40), RED_BRIGHT, True)
    _draw_rotary_knob(dr, 108, 27, 11, -30)
    _draw_lit_button(dr, (140, 14, 170, 40), RED_BRIGHT, True)
    _draw_lit_button(dr, (292, 16, 318, 38), CRT_CYAN, True)
    _draw_lit_button(dr, (334, 16, 360, 38), CRT_CYAN, True)
    _draw_rotary_knob(dr, 392, 27, 11, 25)
    _draw_rotary_knob(dr, 434, 27, 11, -60)
    for kx in (48, 92, 176, 218, 352, 394):
        _draw_rotary_knob(dr, kx, 482, 12, (kx * 3) % 160 - 110)
    _draw_lit_button(dr, (274, 468, 310, 492), AMBER_BRIGHT, True)
    _draw_lit_button(dr, (408, 482, 438, 504), RED_BRIGHT, True)

    # --- Quadrant 1 (Top-Right: Deflector Shield & Core Engineering Schematic) ---
    q1_crt = (534, 62, 998, 448)
    _draw_beveled_frame(dr, (528, 56, 1004, 454), fill=BEZEL_SHADOW, border=3)
    _fill_crt_glass(img, q1_crt, grid_step=24)
    dr = ImageDraw.Draw(img)
    dr.rectangle([542, 70, 990, 440], outline=CRT_CYAN, width=2)
    _stamp_aurebesh(img, "DEFLECTORS • CORE", (552, 76, 864, 98), CRT_CYAN_BRIGHT, glow=0.30)
    dr = ImageDraw.Draw(img)
    _draw_deflector_core_schematic(dr, 720, 238, 128)

    # Right twin tall shield capacity columns
    for ci, frac in enumerate((0.86, 0.78)):
        bx = 908 + ci * 36
        dr.rectangle([bx, 98, bx + 24, 418], fill=(8, 28, 54), outline=CRT_CYAN, width=2)
        seg_cnt = 20
        filled = int(seg_cnt * frac)
        for si in range(seg_cnt):
            sy = 406 - si * 15
            col = AMBER_BRIGHT if si >= 17 else (CRT_CYAN_BRIGHT if si < filled else (14, 44, 72))
            dr.rectangle([bx + 4, sy, bx + 20, sy + 10], fill=col)

    # Bottom 3 status telemetry boxes inside Q1 CRT
    for i, lbl in enumerate(("FORE", "AFT", "TURRET")):
        bx = 648 + i * 82
        dr.rectangle([bx, 386, bx + 72, 424], fill=(8, 34, 64), outline=CRT_CYAN, width=2)
        _stamp_aurebesh(img, lbl, (bx + 6, 394, bx + 66, 416), CRT_CYAN_BRIGHT, glow=0.2)
    dr = ImageDraw.Draw(img)

    # Q1 Hardware top & bottom controls
    for ix, col in [
        (542, RED_BRIGHT), (582, RED_BRIGHT), (622, RED_BRIGHT),
        (672, CRT_CYAN), (710, CRT_CYAN), (754, RED_BRIGHT),
        (802, AMBER_BRIGHT), (836, AMBER_BRIGHT), (874, RED_BRIGHT), (912, RED_BRIGHT), (968, RED_BRIGHT),
    ]:
        _draw_lit_button(dr, (ix, 12, ix + 28, 38), col, True)
    for kx in range(554, 744, 36):
        _draw_rotary_knob(dr, kx, 482, 12, (kx * 5) % 150 - 95)
    _draw_lit_button(dr, (766, 464, 792, 498), RED_BRIGHT, True)
    _draw_rotary_knob(dr, 816, 482, 11, 20)
    _draw_rotary_knob(dr, 850, 482, 11, -55)
    for ix in (880, 912, 944, 976):
        _draw_lit_button(dr, (ix, 470, ix + 24, 494), CRT_CYAN, True)

    # --- Quadrant 2 (Bottom-Left: Top-Down Dynamic-Class Hull Schematic) ---
    q2_crt = (24, 574, 484, 958)
    _draw_beveled_frame(dr, (18, 568, 490, 964), fill=BEZEL_SHADOW, border=3)
    _fill_crt_glass(img, q2_crt, grid_step=26)
    dr = ImageDraw.Draw(img)
    dr.rectangle([32, 582, 476, 950], outline=CRT_CYAN, width=2)
    _stamp_aurebesh(img, "DYNAMIC-CLASS • HULL", (42, 588, 362, 610), CRT_CYAN_BRIGHT, glow=0.30)
    dr = ImageDraw.Draw(img)
    _draw_ebon_hawk_top_schematic(dr, 202, 774, 162.0)

    # Leader callout lines + right-side deck status indicators
    for cy_l, lbl, col in [
        (648, "COCKPIT", CRT_CYAN_BRIGHT),
        (718, "HYPER", AMBER_BRIGHT),
        (792, "HULL", GREEN_BRIGHT),
        (862, "ENGINES", CRT_CYAN),
    ]:
        dr.line([(296, cy_l), (368, cy_l)], fill=CRT_TEAL, width=2)
        dr.rectangle([372, cy_l - 14, 464, cy_l + 14], fill=(8, 32, 60), outline=CRT_CYAN, width=1)
        dr.rectangle([442, cy_l - 8, 458, cy_l + 8], fill=col)
        _stamp_aurebesh(img, lbl, (376, cy_l - 8, 438, cy_l + 8), IVORY, glow=0.15)
    dr = ImageDraw.Draw(img)

    # Q2 Hardware top & bottom controls
    for ix, col in [
        (36, RED_BRIGHT), (74, RED_BRIGHT), (112, RED_BRIGHT),
        (162, CRT_CYAN), (222, CRT_CYAN),
        (294, AMBER_BRIGHT), (328, AMBER_BRIGHT), (388, RED_BRIGHT),
    ]:
        _draw_lit_button(dr, (ix, 524, ix + 28, 550), col, True)
    for kx in range(62, 246, 36):
        _draw_rotary_knob(dr, kx, 992, 12, (kx * 4) % 150 - 90)
    _draw_lit_button(dr, (268, 980, 294, 1004), GREEN_BRIGHT, True)
    _draw_lit_button(dr, (302, 980, 328, 1004), GREEN_BRIGHT, True)
    _draw_rotary_knob(dr, 356, 992, 12, -25)
    _draw_rotary_knob(dr, 392, 992, 12, 45)
    _draw_lit_button(dr, (442, 980, 468, 1004), GREEN_BRIGHT, True)

    # --- Quadrant 3 (Bottom-Right: Navicomputer & Long-Range Sensor Scope) ---
    q3_crt = (530, 574, 996, 962)
    _draw_beveled_frame(dr, (524, 568, 1002, 968), fill=BEZEL_SHADOW, border=3)
    _fill_crt_glass(img, q3_crt, grid_step=28)
    dr = ImageDraw.Draw(img)
    dr.rectangle([538, 582, 988, 954], outline=CRT_CYAN, width=2)
    _stamp_aurebesh(img, "NAVICOMPUTER • SENSORS", (548, 588, 898, 610), CRT_CYAN_BRIGHT, glow=0.30)
    dr = ImageDraw.Draw(img)
    _draw_astrogation_scope(dr, (538, 608, 988, 954))

    # Q3 Hardware top & bottom controls
    for ix, col in [
        (552, RED_BRIGHT), (630, RED_BRIGHT), (656, RED_BRIGHT),
        (874, CRT_CYAN), (912, CRT_CYAN),
    ]:
        _draw_lit_button(dr, (ix, 524, ix + 24, 554), col, True)
    _draw_rotary_knob(dr, 642, 994, 12, -40)
    _draw_rotary_knob(dr, 678, 994, 12, 30)
    for ix in (748, 784, 820, 856):
        _draw_lit_button(dr, (ix, 982, ix + 26, 1004), CRT_CYAN, True)

    arr = _add_noise_grain(np.asarray(img), seed=301, strength=3.2)
    out_path.parent.mkdir(parents=True, exist_ok=True)
    Image.fromarray(arr, mode="RGB").save(out_path, compress_level=6)


# ---------------------------------------------------------------------------
# 2. leh_scre02.png (1024x1024) — Cockpit Instruments, Dash, Dials, Sliders & Racks
# ---------------------------------------------------------------------------

def _draw_telemetry_bars_crt(
    img: Image.Image,
    box: tuple[int, int, int, int],
    seed: int = 1,
    header: str = "SYS",
    violet: bool = False,
) -> None:
    x0, y0, x1, y1 = box
    bg_d = CRT_VIOLET_BG if violet else CRT_COBALT_BG
    bg_m = (28, 28, 92) if violet else (18, 42, 114)
    _fill_crt_glass(img, box, bg_deep=bg_d, bg_mid=bg_m, grid_col=(36, 76, 152), grid_step=16, scanline_strength=0.16)
    dr = ImageDraw.Draw(img)
    dr.rectangle([x0, y0, x1, y1], outline=CRT_CYAN if not violet else CRT_VIOLET_GLOW, width=2)
    w, h = x1 - x0, y1 - y0
    if h >= 36 and w >= 52:
        _stamp_aurebesh(img, header, (x0 + 5, y0 + 4, min(x1 - 5, x0 + w - 6), y0 + 16), CRT_CYAN_BRIGHT, glow=0.2)
        dr = ImageDraw.Draw(img)
        y_start = y0 + 20
    else:
        y_start = y0 + 6
    rng = np.random.default_rng(seed)
    row_h = 7 if h >= 64 else 5
    y = y_start
    while y + row_h <= y1 - 4:
        # Two columns of Star Wars digital telemetry bars & data pips
        mid_x = (x0 + x1) // 2
        if w >= 72:
            for cx0, cx1 in [(x0 + 6, mid_x - 4), (mid_x + 4, x1 - 6)]:
                frac = float(rng.uniform(0.28, 0.94))
                bw = max(4, int((cx1 - cx0) * frac))
                col = AMBER_BRIGHT if frac > 0.84 else (CRT_CYAN_BRIGHT if frac > 0.58 else CRT_COBALT_LINE)
                dr.rectangle([cx0, y, cx0 + bw, y + row_h - 2], fill=col)
        else:
            frac = float(rng.uniform(0.32, 0.95))
            bw = max(4, int((w - 12) * frac))
            col = AMBER_BRIGHT if frac > 0.82 else CRT_CYAN_BRIGHT
            dr.rectangle([x0 + 6, y, x0 + 6 + bw, y + row_h - 2], fill=col)
        y += row_h + 2


def _draw_horizon_radar_scope(img: Image.Image, box: tuple[int, int, int, int], seed: int = 10) -> None:
    """Draws a crisp cobalt-violet Star Wars artificial horizon / sensor scope."""
    x0, y0, x1, y1 = box
    _fill_crt_glass(img, box, bg_deep=(14, 16, 54), bg_mid=(28, 30, 102), grid_col=(48, 56, 138), grid_step=14, scanline_strength=0.14)
    dr = ImageDraw.Draw(img)
    dr.rectangle([x0, y0, x1, y1], outline=(84, 134, 224), width=2)
    cx = (x0 + x1) // 2 + 6
    cy = (y0 + y1) // 2
    r = max(12, min(x1 - x0, y1 - y0) // 2 - 12)
    dr.ellipse([cx - r, cy - r, cx + r, cy + r], outline=CRT_CYAN_BRIGHT, width=2)
    dr.ellipse([cx - r // 2, cy - r // 2, cx + r // 2, cy + r // 2], fill=(64, 92, 186), outline=IVORY, width=1)
    # Pitch horizon line + target bracket
    dr.line([(x0 + 6, cy), (x1 - 6, cy)], fill=CRT_CYAN, width=1)
    dr.line([(cx, y0 + 6), (cx, y1 - 6)], fill=CRT_CYAN, width=1)
    # Glowing spherical center reticle
    cr = max(5, r // 3)
    dr.ellipse([cx - cr, cy - cr, cx + cr, cy + cr], fill=(168, 178, 224), outline=CRT_CYAN_BRIGHT, width=1)
    # Left-edge vertical pitch ladder ticks
    for ty in range(y0 + 10, y1 - 8, 9):
        tw = 10 if ((ty - y0) % 18 == 0) else 5
        dr.line([(x0 + 6, ty), (x0 + 6 + tw, ty)], fill=AMBER_BRIGHT if ty == cy else CRT_CYAN, width=1)


def build_leh_scre02(out_path: Path) -> None:
    S = 1024
    img = Image.new("RGB", (S, S), (10, 13, 18))
    dr = ImageDraw.Draw(img)

    # Dark machined starship sub-panel backing plates matching exact UV islands of 003EBOp
    panels = [
        (288, 4, 592, 168),    # Top-center pilot/copilot wide CRT module
        (628, 4, 984, 192),    # Top-right slanted ship schematic module
        (8, 112, 412, 520),    # Upper-left analog dials + telemetry + switches
        (8, 572, 396, 956),    # Lower-left master Ebon Hawk display + sliders
        (404, 444, 584, 1004), # Bottom-center vertical yoke/pedestal strip
        (608, 240, 796, 1004), # Right-center tall vertical side rack #1
        (804, 252, 998, 1004), # Far-right tall vertical side rack #2
    ]
    for box in panels:
        _draw_beveled_frame(dr, box, fill=(22, 28, 36), border=3)

    # =====================================================================
    # REGION A: Top-Center Wide Pilot/Copilot Flight Display (372..560, 28..112)
    # =====================================================================
    _draw_beveled_frame(dr, (366, 22, 566, 118), fill=BEZEL_SHADOW, border=2)
    _fill_crt_glass(img, (370, 26, 562, 114), grid_step=16)
    dr = ImageDraw.Draw(img)
    dr.rectangle([374, 30, 558, 110], outline=CRT_CYAN, width=2)
    _draw_ebon_hawk_aft_schematic(dr, 466, 72, 68.0)
    # Horizon wing ticks flanking the ship silhouette
    for sx in (-1, 1):
        dr.line([(466 + sx * 72, 70), (466 + sx * 86, 70)], fill=AMBER_BRIGHT, width=2)
    # Top-left 4 crimson/amber annunciator lights & lower warning row
    for i in range(4):
        _draw_lit_button(dr, (296 + i * 18, 22, 310 + i * 18, 52), RED_BRIGHT if i < 3 else AMBER_BRIGHT, True)
    for i in range(4):
        _draw_lit_button(dr, (476 + i * 24, 128, 494 + i * 24, 152), RED_BRIGHT if i < 2 else GREEN_BRIGHT, i != 2)

    # =====================================================================
    # REGION B: Top-Right Slanted Ship Schematic Display (672..844, 16..152)
    # =====================================================================
    _draw_beveled_frame(dr, (666, 12, 848, 156), fill=BEZEL_SHADOW, border=2)
    _fill_crt_glass(img, (670, 16, 844, 152), grid_step=18)
    dr = ImageDraw.Draw(img)
    dr.rectangle([674, 20, 840, 148], outline=CRT_CYAN, width=2)
    _draw_ebon_hawk_top_schematic(dr, 742, 74, 56.0)
    # Bottom-left 4 amber-red pilot switches under the slanted display
    for i in range(4):
        _draw_lit_button(dr, (638 + i * 20, 148, 654 + i * 20, 176), RED_BRIGHT if i % 2 == 0 else AMBER_BRIGHT, True)
    # Right-side blue/amber micro-switch grid + mini dial
    for r in range(3):
        for c in range(3):
            bx = 868 + c * 26
            by = 22 + r * 24
            _draw_lit_button(dr, (bx, by, bx + 16, by + 16), CRT_CYAN, (r + c) % 2 == 0)
    _draw_toggle_lever(dr, (848, 52, 862, 98), up=True)
    _draw_analog_gauge(dr, 926, 74, 16, -25)

    # =====================================================================
    # REGION C: Upper-Left Cockpit Instrument Bank (8..412, 112..520)
    # =====================================================================
    # 3x3 recessed analog gauges (attitude / fuel / hydraulics)
    for r in range(3):
        cols = 2 if r == 0 else 3
        start_x = 126 if r == 0 else 86
        for c in range(cols):
            _draw_analog_gauge(dr, start_x + c * 40, 142 + r * 40, 16, needle_deg=-130 + (r * 3 + c) * 32)
    # Twin vertical throttle/power levers above the right telemetry screen
    _draw_toggle_lever(dr, (242, 108, 264, 154), up=True)
    _draw_toggle_lever(dr, (272, 108, 294, 154), up=False)
    # Right dual-column telemetry CRT (240..336, 160..252)
    _draw_telemetry_bars_crt(img, (240, 160, 336, 252), seed=21, header="PWR")
    # Left telemetry CRT (104..192, 272..368)
    _draw_telemetry_bars_crt(img, (104, 272, 192, 368), seed=22, header="NAV")
    dr = ImageDraw.Draw(img)
    # Left-edge vertical ivory switches & emerald status LEDs
    for i in range(3):
        _draw_lit_button(dr, (62, 212 + i * 20, 84, 226 + i * 20), IVORY, True)
    for r in range(2):
        for c in range(2):
            _draw_lit_button(dr, (34 + c * 32, 304 + r * 36, 52 + c * 32, 322 + r * 36), GREEN_BRIGHT, True)
    # Mid-right illuminated red/green indicator column + 3 tall white switches
    for i, col in enumerate((GREEN_BRIGHT, RED_BRIGHT, GREEN_BRIGHT, RED_BRIGHT)):
        _draw_lit_button(dr, (254 + (i % 2) * 38, 276 + (i // 2) * 42, 274 + (i % 2) * 38, 296 + (i // 2) * 42), col, True)
    for i in range(3):
        _draw_toggle_lever(dr, (244 + i * 24, 344, 262 + i * 24, 404), up=(i != 1))
    for i in range(2):
        _draw_lit_button(dr, (346, 304 + i * 54, 372, 336 + i * 54), RED_BRIGHT, True)
    # Lower horizontal control strip (rotary dials, switches, cyan LEDs, red guards)
    _draw_analog_gauge(dr, 54, 434, 18, -45)
    for r in range(2):
        for c in range(4):
            _draw_lit_button(dr, (24 + c * 28, 462 + r * 22, 42 + c * 28, 476 + r * 22), CRT_CYAN, (r + c) % 3 != 0)
    _draw_toggle_lever(dr, (140, 412, 160, 462), up=True)
    _draw_toggle_lever(dr, (172, 412, 192, 462), up=True)
    _draw_analog_gauge(dr, 274, 434, 16, 20)
    for i in range(3):
        _draw_lit_button(dr, (296 + i * 24, 422, 314 + i * 24, 448), RED_BRIGHT if i != 1 else AMBER_BRIGHT, True)
    _draw_analog_gauge(dr, 346, 480, 16, -80)
    _draw_lit_button(dr, (318, 464, 334, 496), RED_BRIGHT, True)

    # =====================================================================
    # REGION D: Lower-Left Master Ebon Hawk Display & Sliders (8..396, 572..956)
    # =====================================================================
    _draw_beveled_frame(dr, (16, 592, 228, 768), fill=BEZEL_SHADOW, border=3)
    _fill_crt_glass(img, (20, 596, 224, 764), grid_step=18)
    dr = ImageDraw.Draw(img)
    dr.rectangle([24, 600, 220, 760], outline=CRT_CYAN, width=2)
    _stamp_aurebesh(img, "HULL", (30, 604, 106, 618), CRT_CYAN_BRIGHT, glow=0.2)
    dr = ImageDraw.Draw(img)
    _draw_ebon_hawk_top_schematic(dr, 122, 688, 74.0)

    # Right of master display: top amber LEDs, horizontal red thruster waveform bar, bottom LEDs
    for i in range(3):
        _draw_lit_button(dr, (254 + i * 26, 596, 274 + i * 26, 616), AMBER_BRIGHT, True)
    _draw_beveled_frame(dr, (242, 646, 368, 690), fill=(26, 10, 12), border=2)
    # Crisp amber-red thruster harmonic waveform
    wpts = []
    for wx in range(248, 362, 4):
        t = (wx - 248) / 114.0
        wy = int(668 + math.sin(t * math.tau * 3.5) * 11.0 * math.sin(t * math.pi))
        wpts.append((wx, wy))
    dr.line(wpts, fill=RED_BRIGHT, width=3)
    dr.line([(248, 668), (362, 668)], fill=AMBER_DIM, width=1)
    for i in range(3):
        _draw_lit_button(dr, (254 + i * 26, 706, 274 + i * 26, 726), RED_BRIGHT if i < 2 else AMBER_BRIGHT, True)
    _draw_lit_button(dr, (342, 728, 366, 764), RED_BRIGHT, True)

    # Lower-left panel: 2x4 rotary knobs, 3 horizontal red trim sliders, bottom-right 3-col CRT
    for r in range(2):
        for c in range(4):
            _draw_rotary_knob(dr, 42 + c * 36, 804 + r * 36, 13, -100 + (r * 4 + c) * 28)
    for i in range(3):
        _draw_lit_button(dr, (26 + i * 26, 858, 46 + i * 26, 888), RED_BRIGHT if i != 2 else AMBER_BRIGHT, True)
    _draw_analog_gauge(dr, 56, 912, 16, -20)
    for i in range(3):
        _draw_lit_button(dr, (82 + i * 22, 906, 96 + i * 22, 922), CRT_CYAN, True)
    _draw_toggle_lever(dr, (150, 884, 168, 932), up=False)
    _draw_analog_gauge(dr, 194, 916, 16, 35)
    # 3 crisp horizontal red-handled power trim sliders (196..376, 790..872)
    for i, pos_f in enumerate((0.22, 0.34, 0.18)):
        sy = 796 + i * 26
        dr.rectangle([198, sy, 374, sy + 18], fill=(12, 15, 20), outline=(74, 84, 96), width=1)
        dr.line([(204, sy + 9), (368, sy + 9)], fill=IVORY, width=2)
        hx = 206 + int(pos_f * 130)
        _draw_lit_button(dr, (hx, sy + 1, hx + 28, sy + 17), RED_BRIGHT, True, split_bar=True)
    # Bottom-right 3-column blue telemetry bar CRT (196..376, 888..948)
    _draw_telemetry_bars_crt(img, (218, 888, 376, 948), seed=24, header="TRIM")

    # =====================================================================
    # REGION E: Bottom-Center Yoke / Center Pedestal Strip (404..584, 444..1004)
    # =====================================================================
    dr = ImageDraw.Draw(img)
    _draw_lit_button(dr, (486, 474, 504, 492), GREEN_BRIGHT, True)
    _draw_lit_button(dr, (486, 524, 504, 542), GREEN_BRIGHT, True)
    _draw_lit_button(dr, (512, 524, 530, 542), AMBER_BRIGHT, True)
    for i in range(3):
        _draw_analog_gauge(dr, 444 + i * 42, 592, 16, -60 + i * 50)
    # Tall narrow vertical flight-computer CRT (464..512, 632..736)
    _draw_telemetry_bars_crt(img, (464, 632, 512, 736), seed=25, header="FLT")
    dr = ImageDraw.Draw(img)
    for r in range(2):
        for c in range(2):
            _draw_lit_button(dr, (466 + c * 28, 746 + r * 20, 482 + c * 28, 760 + r * 20), CRT_CYAN, True)
    # 3 vertical illuminated breaker switches
    for i in range(3):
        _draw_lit_button(dr, (434 + i * 32, 792, 454 + i * 32, 808), CRT_CYAN, True)
        _draw_toggle_lever(dr, (432 + i * 32, 814, 456 + i * 32, 862), up=(i % 2 == 0))
    # Iconic 5x4 backlit red/amber/ivory keypad matrix (426..554, 876..968)
    pad_colors = [
        [RED_BRIGHT, RED_BRIGHT, AMBER_BRIGHT, IVORY, AMBER_BRIGHT],
        [IVORY, AMBER_BRIGHT, IVORY, RED_BRIGHT, IVORY],
        [AMBER_BRIGHT, IVORY, RED_BRIGHT, IVORY, AMBER_BRIGHT],
        [IVORY, AMBER_BRIGHT, IVORY, IVORY, RED_BRIGHT],
    ]
    for r in range(4):
        for c in range(5):
            bx = 428 + c * 25
            by = 876 + r * 22
            _draw_lit_button(dr, (bx, by, bx + 19, by + 16), pad_colors[r][c], True)

    # =====================================================================
    # REGION F: Right-Center Tall Vertical Side Rack #1 (608..796, 240..1004)
    # =====================================================================
    for i in range(2):
        _draw_lit_button(dr, (648, 286 + i * 26, 668, 304 + i * 26), CRT_CYAN, True)
    for r in range(2):
        for c in range(2):
            _draw_rotary_knob(dr, 732 + c * 32, 284 + r * 32, 12, -30 + r * 40)
    # Twin crimson alarm bars + 3 vertical copper/amber analog gauges
    _draw_lit_button(dr, (648, 354, 684, 378), RED_BRIGHT, True)
    _draw_lit_button(dr, (648, 434, 684, 458), RED_BRIGHT, True)
    for i in range(3):
        _draw_analog_gauge(dr, 754, 372 + i * 44, 17, -90 + i * 55)
    # Status LED bank (cyan + emerald)
    for r in range(2):
        _draw_lit_button(dr, (648, 496 + r * 22, 666, 512 + r * 22), CRT_CYAN, True)
        for c in range(3):
            _draw_lit_button(dr, (686 + c * 28, 496 + r * 22, 704 + c * 28, 512 + r * 22), GREEN_BRIGHT, True)
    # 4 vertical fader channels
    for i in range(4):
        fx = 674 + i * 26
        dr.rectangle([fx, 560, fx + 18, 626], fill=(12, 16, 22), outline=(66, 76, 88), width=1)
        _draw_lit_button(dr, (fx + 1, 564, fx + 17, 582), AMBER_BRIGHT, True)
    # Circular Artificial Horizon / Sensor Scope (688..784, 720..800)
    _draw_horizon_radar_scope(img, (688, 718, 782, 800), seed=31)
    dr = ImageDraw.Draw(img)
    _draw_lit_button(dr, (688, 692, 720, 712), RED_BRIGHT, True)
    for i in range(5):
        _draw_lit_button(dr, (652, 722 + i * 16, 668, 734 + i * 16), CRT_CYAN, True)
    # 3-tier narrow blue telemetry readout left of throttle tracks (624..684, 812..992)
    for i, lbl in enumerate(("PWR", "SHD", "NAV")):
        _draw_telemetry_bars_crt(img, (624, 818 + i * 56, 682, 868 + i * 56), seed=40 + i, header=lbl)
    dr = ImageDraw.Draw(img)
    # 3 tall precision vertical throttle / hyperdrive lever tracks (694..774, 814..986)
    for i in range(3):
        tx = 696 + i * 27
        dr.rectangle([tx, 814, tx + 20, 984], fill=(12, 16, 22), outline=(72, 82, 92), width=1)
        dr.line([(tx + 10, 822), (tx + 10, 976)], fill=IVORY, width=2)
        _draw_lit_button(dr, (tx + 1, 820, tx + 19, 856), RED_BRIGHT, True, split_bar=True)

    # =====================================================================
    # REGION G: Far-Right Tall Vertical Side Rack #2 (804..998, 252..1004)
    # =====================================================================
    _draw_lit_button(dr, (826, 276, 856, 294), CRT_CYAN, True)
    _draw_lit_button(dr, (914, 276, 932, 294), GREEN_BRIGHT, True)
    # Stacked CRT #1 (884..980, 304..352)
    _draw_telemetry_bars_crt(img, (884, 304, 980, 354), seed=51, header="COM")
    dr = ImageDraw.Draw(img)
    for i in range(3):
        _draw_lit_button(dr, (880 + i * 28, 368, 898 + i * 28, 384), GREEN_BRIGHT, True)
    # Stacked CRT #2: Circular Artificial Horizon / Sensor Scope (880..976, 400..488)
    _draw_horizon_radar_scope(img, (880, 400, 978, 490), seed=52)
    dr = ImageDraw.Draw(img)
    for i in range(5):
        _draw_lit_button(dr, (852, 404 + i * 16, 868, 416 + i * 16), CRT_CYAN, True)
    # Red dual alerts + Stacked CRT #3 (884..980, 568..620)
    _draw_lit_button(dr, (886, 526, 916, 548), RED_BRIGHT, True)
    _draw_lit_button(dr, (932, 526, 962, 548), RED_BRIGHT, True)
    _draw_telemetry_bars_crt(img, (884, 568, 980, 622), seed=53, header="SNS")
    dr = ImageDraw.Draw(img)
    # Mid status LEDs & amber warning bar
    for r in range(2):
        for c in range(2):
            _draw_lit_button(dr, (888 + c * 46, 642 + r * 36, 906 + c * 46, 658 + r * 36), GREEN_BRIGHT, True)
    for r in range(2):
        for c in range(2):
            col = RED_BRIGHT if (r == 0 and c == 0) else GREEN_BRIGHT
            _draw_lit_button(dr, (888 + c * 46, 736 + r * 34, 906 + c * 46, 752 + r * 34), col, True)
    for i in range(3):
        _draw_lit_button(dr, (886 + i * 32, 804, 912 + i * 32, 822), AMBER_BRIGHT, True)
    # Stacked CRT #4 (884..976, 840..928)
    _draw_telemetry_bars_crt(img, (884, 840, 978, 930), seed=54, header="LOG")
    dr = ImageDraw.Draw(img)
    for i in range(3):
        _draw_lit_button(dr, (830 + i * 20, 946, 846 + i * 20, 972), AMBER_BRIGHT, True)
    _draw_lit_button(dr, (940, 954, 958, 972), GREEN_BRIGHT, True)
    # Vertical toggle strip running down left edge of Rack #2
    for ty in range(310, 880, 44):
        _draw_rotary_knob(dr, 830, ty, 8, (ty * 7) % 140 - 70)

    arr = _add_noise_grain(np.asarray(img), seed=302, strength=3.0)
    out_path.parent.mkdir(parents=True, exist_ok=True)
    Image.fromarray(arr, mode="RGB").save(out_path, compress_level=6)


# ---------------------------------------------------------------------------
# 3. leh_panel01.png (1024x1024) — 4-Tier Industrial Durasteel Bulkhead Switchboards
# ---------------------------------------------------------------------------

def _draw_square_key_grid(
    dr: ImageDraw.ImageDraw,
    x0: int,
    y0: int,
    cols: int,
    rows: int,
    kw: int,
    kh: int,
    gap: int,
    seed: int = 1,
) -> None:
    rng = np.random.default_rng(seed)
    for r in range(rows):
        for c in range(cols):
            bx = x0 + c * (kw + gap)
            by = y0 + r * (kh + gap)
            v = float(rng.random())
            if v > 0.78:
                col = AMBER_BRIGHT
            elif v > 0.32:
                col = IVORY
            else:
                col = (124, 138, 146)
            _draw_lit_button(dr, (bx, by, bx + kw, by + kh), col, lit=(v > 0.25))


def build_leh_panel01(out_path: Path) -> None:
    """
    4 horizontal brushed durasteel industrial ship switchboard tiers matching exact vanilla
    row splits (`0..256`, `256..512`, `512..768`, `768..1024`) with crisp knobs, backlit ivory/
    amber mechanical keys, recessed diagnostic tape/holodisk bays, and subtle technical markings.
    """
    S = 1024
    img = Image.new("RGB", (S, S), (32, 38, 46))
    dr = ImageDraw.Draw(img)

    # Tier structural dividers & recessed cable troughs
    for ty in (0, 256, 512, 768):
        _draw_beveled_frame(dr, (4, ty + 4, 1020, ty + 252), fill=(44, 52, 62), border=4)
        # Fine rivet strip along top & bottom of each tier
        for rx in range(20, 1010, 48):
            dr.ellipse([rx - 2, ty + 10, rx + 2, ty + 14], fill=(82, 92, 102))

    # --- TIER 0 (y = 0..256): Overhead Breaker & Dial Bank + Conduit Trough ---
    dr.rectangle([16, 174, 1008, 240], fill=(22, 27, 34), outline=(70, 80, 90), width=2)
    for cy in (192, 212, 228):
        dr.line([(24, cy), (1000, cy)], fill=(58, 68, 78), width=4)
        dr.line([(24, cy - 1), (1000, cy - 1)], fill=(86, 98, 108), width=1)
    # Left 2x3 rotary knobs
    for r in range(2):
        for c in range(3):
            _draw_rotary_knob(dr, 46 + c * 36, 58 + r * 54, 14, -75 + (r * 3 + c) * 30)
    # 6 tall grey selector modules across top-left-center
    for i in range(6):
        mx = 172 + i * 42
        _draw_beveled_frame(dr, (mx, 24, mx + 34, 88), fill=(86, 96, 104), border=2)
        dr.ellipse([mx + 8, 50, mx + 26, 68], fill=IVORY, outline=(46, 54, 62), width=2)
    _draw_square_key_grid(dr, 174, 98, 4, 2, 26, 22, 6, seed=61)
    for c in range(3):
        _draw_rotary_knob(dr, 336 + c * 30, 126, 12, -35 + c * 40)
    # Center-right framed dial & key clusters
    _draw_beveled_frame(dr, (430, 26, 554, 152), fill=(36, 44, 52), border=3, hi=IVORY)
    for r in range(2):
        for c in range(2):
            _draw_rotary_knob(dr, 462 + c * 38, 62 + r * 52, 14, -20 + r * 50)
    dr.rectangle([524, 34, 544, 142], fill=IVORY)
    _draw_beveled_frame(dr, (592, 30, 726, 152), fill=(36, 44, 52), border=3, hi=IVORY)
    _draw_square_key_grid(dr, 604, 92, 3, 2, 28, 22, 6, seed=62)
    # Right toggle & backlit strip
    _draw_square_key_grid(dr, 856, 114, 7, 1, 18, 24, 3, seed=63)
    for i in range(2):
        _draw_beveled_frame(dr, (848 + i * 42, 28, 882 + i * 42, 86), fill=(82, 92, 102), border=2)
        dr.ellipse([856 + i * 42, 52, 874 + i * 42, 70], fill=IVORY)

    # --- TIER 1 (y = 256..512): Diagnostic Drives, Gauges & Analog Meters ---
    # Far-left 3x3 rotary bank
    for r in range(3):
        for c in range(3):
            _draw_rotary_knob(dr, 32 + c * 30, 308 + r * 44, 12, -80 + (r * 3 + c) * 26)
    dr.rectangle([16, 446, 114, 492], fill=IVORY, outline=(72, 80, 88), width=2)
    # Framed 3-knob strip + vertical diagnostic holodisk bay
    _draw_beveled_frame(dr, (126, 274, 190, 488), fill=(34, 42, 50), border=3, hi=IVORY)
    for r in range(3):
        _draw_rotary_knob(dr, 158, 316 + r * 48, 14, -40 + r * 45)
    _draw_beveled_frame(dr, (200, 276, 284, 488), fill=(26, 32, 40), border=3)
    for dy in (338, 412):
        dr.ellipse([224, dy - 18, 260, dy + 18], fill=(76, 86, 94), outline=IVORY, width=2)
        dr.ellipse([234, dy - 8, 250, dy + 8], fill=(24, 28, 34))
    # Mid-left 3x3 knobs + 4-tier recessed readouts
    for r in range(3):
        for c in range(2):
            _draw_rotary_knob(dr, 328 + c * 34, 308 + r * 44, 12, -55 + (r + c) * 35)
    for i in range(4):
        dr.rectangle([404, 286 + i * 32, 502, 308 + i * 32], fill=(24, 30, 38), outline=(84, 94, 104), width=2)
    for r in range(2):
        for c in range(2):
            _draw_rotary_knob(dr, 426 + c * 52, 434 + r * 36, 12, 20 - r * 60)
    # Center-right wide monitor-plate & ivory label bars + 5 bottom knobs
    _draw_beveled_frame(dr, (526, 276, 738, 490), fill=(32, 40, 48), border=3)
    for i in range(3):
        dr.rectangle([536, 376 + i * 24, 638, 392 + i * 24], fill=IVORY)
    dr.ellipse([654, 326, 706, 378], fill=(24, 30, 38), outline=(92, 104, 114), width=3)
    for c in range(5):
        _draw_rotary_knob(dr, 548 + c * 40, 456, 13, -70 + c * 35)
    # Right twin vertical holodisk drives + speaker/sensor circles
    for bx in (756, 846):
        _draw_beveled_frame(dr, (bx, 280, bx + 78, 436), fill=(24, 30, 38), border=3)
        for dy in (326, 388):
            dr.ellipse([bx + 22, dy - 16, bx + 54, dy + 16], fill=(78, 88, 96), outline=IVORY, width=2)
    for dy in (330, 412):
        dr.ellipse([956, dy - 22, 1002, dy + 22], fill=(28, 34, 42), outline=(96, 108, 118), width=3)

    # --- TIER 2 (y = 512..768): Upper Ribbed Duct + Lower Rocker & Knob Console ---
    dr.rectangle([16, 524, 1008, 606], fill=(24, 30, 38), outline=(66, 76, 86), width=2)
    for cy in range(538, 598, 16):
        dr.line([(20, cy), (1004, cy)], fill=(58, 68, 78), width=5)
        dr.line([(20, cy - 2), (1004, cy - 2)], fill=(90, 102, 112), width=1)
    # Lower console strip (y=616..752)
    _draw_beveled_frame(dr, (16, 616, 1008, 752), fill=(36, 44, 52), border=3, hi=IVORY)
    for r in range(2):
        for c in range(2):
            _draw_rotary_knob(dr, 126 + c * 46, 650 + r * 54, 15, -35 + (r + c) * 40)
    _draw_square_key_grid(dr, 218, 646, 4, 3, 24, 24, 6, seed=64)
    for r in range(2):
        for c in range(4):
            _draw_rotary_knob(dr, 384 + c * 34, 656 + r * 48, 12, -80 + (r * 4 + c) * 24)
    # Right breaker lever bank (5 tall white toggles + dials)
    for i in range(5):
        _draw_toggle_lever(dr, (718 + i * 32, 658, 740 + i * 32, 728), up=(i % 2 == 0))
    for c in range(4):
        _draw_rotary_knob(dr, 888 + c * 28, 668, 11, -50 + c * 30)
        _draw_rotary_knob(dr, 888 + c * 28, 714, 11, 45 - c * 28)

    # --- TIER 3 (y = 768..1024): Keypad Matrices + Iconic Arched Central Bay ---
    for r in range(3):
        _draw_rotary_knob(dr, 38, 804 + r * 52, 14, -45 + r * 40)
    # Left 3x8 backlit ivory keypad matrix
    _draw_square_key_grid(dr, 86, 786, 8, 3, 18, 18, 4, seed=65)
    _draw_square_key_grid(dr, 86, 864, 8, 2, 18, 18, 4, seed=66)
    _draw_square_key_grid(dr, 86, 922, 8, 1, 18, 16, 4, seed=67)
    # Small recessed diagnostic display plate
    _draw_beveled_frame(dr, (314, 846, 376, 902), fill=IVORY, border=3)
    dr.rectangle([326, 858, 364, 890], fill=(32, 40, 48))
    # Iconic dark recessed semicircular arch housing 5 backlit selector buttons
    dr.pieslice([436, 830, 682, 1068], start=180, end=360, fill=(14, 18, 24), outline=(88, 98, 108), width=4)
    dr.pieslice([466, 862, 652, 1038], start=180, end=360, fill=(38, 46, 54), outline=(70, 80, 90), width=2)
    _draw_square_key_grid(dr, 520, 882, 2, 1, 24, 22, 8, seed=68)
    _draw_square_key_grid(dr, 496, 914, 3, 1, 24, 22, 8, seed=69)
    # Knobs above arch
    for kx in (454, 492, 622, 658):
        _draw_rotary_knob(dr, kx, 816, 13, (kx * 3) % 140 - 70)
    # Right keypad matrix & vertical column switches
    _draw_square_key_grid(dr, 856, 786, 6, 3, 20, 18, 4, seed=70)
    _draw_square_key_grid(dr, 856, 888, 6, 2, 20, 18, 4, seed=71)
    # Bottom conduit rail + 5 small gauge pips
    dr.rectangle([16, 976, 1008, 1012], fill=(22, 27, 34), outline=(70, 80, 90), width=2)
    for c in range(6):
        _draw_rotary_knob(dr, 72 + c * 32, 994, 9, -30 + c * 25)

    # Recessed ivory technical nameplate & authentic Aurebesh hardware legends
    dr.rectangle([308, 792, 408, 818], fill=IVORY, outline=(72, 80, 88), width=2)
    _stamp_aurebesh(img, "DYNAMIC", (314, 796, 402, 814), (24, 30, 38), glow=0.0)
    _stamp_aurebesh(img, "SYS", (24, 456, 104, 482), (24, 30, 38), glow=0.0)
    # Subtle warm/emerald micro-LED status pips on hardware bays for authentic studio miniature depth
    dr = ImageDraw.Draw(img)
    for lx, ly, lc in [
        (540, 294, GREEN_BRIGHT), (558, 294, GREEN_BRIGHT), (576, 294, AMBER_BRIGHT),
        (606, 46, GREEN_BRIGHT), (626, 46, CRT_CYAN), (646, 46, AMBER_BRIGHT),
        (556, 648, CRT_CYAN), (576, 648, GREEN_BRIGHT), (596, 648, RED_BRIGHT),
    ]:
        dr.ellipse([lx - 4, ly - 4, lx + 4, ly + 4], fill=lc, outline=BEZEL_SHADOW)

    arr = _add_noise_grain(np.asarray(img), seed=303, strength=4.2)
    out_path.parent.mkdir(parents=True, exist_ok=True)
    Image.fromarray(arr, mode="RGB").save(out_path, compress_level=6)


def main() -> int:
    ap = argparse.ArgumentParser(description="Build Clean-Room Lore-Accurate Ebon Hawk Computer Screens (1024x1024)")
    ap.add_argument(
        "--out-dir",
        type=Path,
        default=Path(__file__).resolve().parents[2] / "pack" / "textures" / "overrides",
    )
    args = ap.parse_args()
    out_dir = args.out_dir.resolve()
    out_dir.mkdir(parents=True, exist_ok=True)

    print("Generating clean-room 1024x1024 Ebon Hawk cockpit & Galaxy Map console screens...")
    build_leh_scre01(out_dir / "leh_scre01.png")
    print(f"  wrote {out_dir / 'leh_scre01.png'} ({(out_dir / 'leh_scre01.png').stat().st_size / 1024:.1f} KB)")
    build_leh_scre02(out_dir / "leh_scre02.png")
    print(f"  wrote {out_dir / 'leh_scre02.png'} ({(out_dir / 'leh_scre02.png').stat().st_size / 1024:.1f} KB)")
    build_leh_panel01(out_dir / "leh_panel01.png")
    print(f"  wrote {out_dir / 'leh_panel01.png'} ({(out_dir / 'leh_panel01.png').stat().st_size / 1024:.1f} KB)")
    print("  preserved retail leh_scre03 (bottom-left Galaxy Map panel) untouched!")
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
