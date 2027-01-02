#!/usr/bin/env python3
"""
Clean-Room 3951 BBY Telos / Corellian Swoop Pit-Stop Garage (`pr_swoop_paddock.glb`)
& Swoop Track Timing Telemetry Monitor (`pr_swp_monitor.glb`) — Blender 4.5 Asset Pipeline.

Usage:
  1. Generate & inspect 2K PBR textures only (pure Python, no Blender):
       python tools/assets/build_swoop_paddock_glb.py --textures-only
  2. Build both GLBs in Blender 4.5 (`-t 4` single-slot policy):
       "C:\\Program Files\\Blender Foundation\\Blender 4.5\\blender.exe" -t 4 --background ^
           --python tools/assets/build_swoop_paddock_glb.py -- --all

Spatial & Collision Guarantees (Native KOTOR II Odyssey +Z-up, +Y-forward, `odyssey_z_up=true`):
  - `pr_swoop_paddock.glb`:
      * Exact walkable flat deck at Z = 0.000 covering X = -9.0..+9.0, Y = -12.0..+12.0
        (chamfered armored skirt Z = -0.36..0.00).
      * Covered Pit-Stop Garage Bay on LEFT (X = -9.0..-1.0, Y = -11.4..+11.4, soffit Z >= 4.25):
        back bulkhead inner face X <= -8.45 (clear of all lockers/terminals at X = -7.8..-7.2),
        6 chamfered octagonal steel arch ribs at Y = -10.8, -6.5, -2.2, +2.2, +6.5, +10.8
        (every pilaster sits cleanly between back-wall props!), 4 armored trackside columns at
        X = -1.25, Y = -10.8, -3.6, +3.6, +10.8, recessed overhead hangar lights, dual fuel
        manifolds, and an overhead yellow/gunmetal I-beam hydraulic engine-hoist trolley clear
        above Z = 3.35 m.
      * Open Orbital Launch Runway on RIGHT (X = -1.0..+9.0): open sky overhead, armored low
        trackside safety barrier along X = +8.25..+9.00 (clear of Marshal at X = +5.2/+6.6),
        and a sculpted double-chord overhead Start-Grid Launch Gantry Arch at Y = +9.6..+10.4
        (clearance Z >= 4.45 m) with hooded RED/AMBER/GREEN countdown signal lamps & backlit
        upright Aurebesh header fascia!
  - `pr_swp_monitor.glb`:
      * Millimeter-faithful to vanilla `plc_swpmon01` (`X = [-0.65..+0.95], Y = [-0.52..+0.52],
        Z = [+0.20..+1.58]`, main curved CRT screen facing `-X` tilted 25 deg downward, rear
        radiator louvers & articulated ribbed conduit mounting arm extending to `+X = +0.94`,
        top ceiling-yoke strut to `Z = +1.58`, plus sleek side status telemetry bars on `-Y/+Y`).
      * Fits BOTH `207tel` Cantina walls (`plc_swpmon01`) AND `211tel`/`371nar`/`510ond` Swoop
        Pit overhead mounts (`pr_pit_mon` at Z = 3.25)!

100% clean-room procedural PBR textures & Blender geometry; bloom-safe peak RGB <= 205/255;
0% inverted UV triangles; 0 red backfaces.
"""
from __future__ import annotations

import argparse
import math
import os
import sys
from pathlib import Path

import numpy as np

_TOOLS_DIR = Path(__file__).resolve().parent
if str(_TOOLS_DIR) not in sys.path:
    sys.path.insert(0, str(_TOOLS_DIR))


def _ensure_aurebesh_glyphs():
    import build_nar_shaddaa_assets as bns

    extra: dict[str, list[tuple[tuple[float, float], tuple[float, float]]]] = {
        "2": [((0.18, 0.84), (0.82, 0.84)), ((0.82, 0.84), (0.82, 0.50)), ((0.18, 0.50), (0.82, 0.50)), ((0.18, 0.50), (0.18, 0.16)), ((0.18, 0.16), (0.82, 0.16))],
        "4": [((0.20, 0.86), (0.20, 0.46)), ((0.20, 0.46), (0.84, 0.46)), ((0.70, 0.86), (0.70, 0.14))],
        "5": [((0.82, 0.84), (0.20, 0.84)), ((0.20, 0.84), (0.20, 0.50)), ((0.20, 0.50), (0.82, 0.50)), ((0.82, 0.50), (0.82, 0.16)), ((0.20, 0.16), (0.82, 0.16))],
        "6": [((0.80, 0.84), (0.20, 0.84)), ((0.20, 0.84), (0.20, 0.16)), ((0.20, 0.16), (0.82, 0.16)), ((0.82, 0.16), (0.82, 0.50)), ((0.20, 0.50), (0.82, 0.50))],
        "7": [((0.18, 0.84), (0.84, 0.84)), ((0.84, 0.84), (0.44, 0.14)), ((0.38, 0.50), (0.74, 0.50))],
        "8": [((0.20, 0.84), (0.80, 0.84)), ((0.20, 0.50), (0.80, 0.50)), ((0.20, 0.16), (0.80, 0.16)), ((0.20, 0.16), (0.20, 0.84)), ((0.80, 0.16), (0.80, 0.84))],
        "9": [((0.20, 0.84), (0.80, 0.84)), ((0.20, 0.84), (0.20, 0.48)), ((0.20, 0.48), (0.80, 0.48)), ((0.80, 0.84), (0.80, 0.16)), ((0.22, 0.16), (0.80, 0.16))],
        ":": [((0.46, 0.68), (0.54, 0.68)), ((0.46, 0.32), (0.54, 0.32))],
        ".": [((0.46, 0.20), (0.54, 0.20))],
        "/": [((0.24, 0.14), (0.76, 0.86))],
    }
    for k, v in extra.items():
        bns.CANON_AUREBESH.setdefault(k, v)
    return bns


def _expected_tex_paths(tex_dir: Path) -> dict[str, Path]:
    return {
        "deck_albedo": tex_dir / "paddock_deck_albedo.png",
        "deck_normal": tex_dir / "paddock_deck_normal.png",
        "deck_rough": tex_dir / "paddock_deck_rough.png",
        "wall_albedo": tex_dir / "paddock_wall_albedo.png",
        "wall_normal": tex_dir / "paddock_wall_normal.png",
        "wall_rough": tex_dir / "paddock_wall_rough.png",
        "steel_albedo": tex_dir / "paddock_steel_albedo.png",
        "steel_normal": tex_dir / "paddock_steel_normal.png",
        "steel_rough": tex_dir / "paddock_steel_rough.png",
        "hoist_albedo": tex_dir / "paddock_hoist_albedo.png",
        "hoist_normal": tex_dir / "paddock_hoist_normal.png",
        "hoist_rough": tex_dir / "paddock_hoist_rough.png",
        "brass_albedo": tex_dir / "paddock_brass_albedo.png",
        "brass_normal": tex_dir / "paddock_brass_normal.png",
        "brass_rough": tex_dir / "paddock_brass_rough.png",
        "grid_red_albedo": tex_dir / "paddock_grid_red_albedo.png",
        "grid_red_normal": tex_dir / "paddock_grid_red_normal.png",
        "grid_red_rough": tex_dir / "paddock_grid_red_rough.png",
        "grid_amber_albedo": tex_dir / "paddock_grid_amber_albedo.png",
        "grid_amber_normal": tex_dir / "paddock_grid_amber_normal.png",
        "grid_amber_rough": tex_dir / "paddock_grid_amber_rough.png",
        "grid_green_albedo": tex_dir / "paddock_grid_green_albedo.png",
        "grid_green_normal": tex_dir / "paddock_grid_green_normal.png",
        "grid_green_rough": tex_dir / "paddock_grid_green_rough.png",
        "grid_cyan_albedo": tex_dir / "paddock_grid_cyan_albedo.png",
        "grid_cyan_normal": tex_dir / "paddock_grid_cyan_normal.png",
        "grid_cyan_rough": tex_dir / "paddock_grid_cyan_rough.png",
        "gantry_sign": tex_dir / "paddock_gantry_sign.png",
        "gantry_sign_normal": tex_dir / "paddock_gantry_sign_normal.png",
        "gantry_sign_rough": tex_dir / "paddock_gantry_sign_rough.png",
        "light_tex": tex_dir / "paddock_light.png",
        "light_normal": tex_dir / "paddock_light_normal.png",
        "light_rough": tex_dir / "paddock_light_rough.png",
        "mon_albedo": tex_dir / "swpmon_chassis_albedo.png",
        "mon_normal": tex_dir / "swpmon_chassis_normal.png",
        "mon_rough": tex_dir / "swpmon_chassis_rough.png",
        "mon_screen": tex_dir / "swpmon_screen.png",
        "mon_screen_normal": tex_dir / "swpmon_screen_normal.png",
        "mon_screen_rough": tex_dir / "swpmon_screen_rough.png",
    }


# ---------------------------------------------------------------------------
# Helpers: Bloom-Safe PBR Texture Synthesis (Albedo + Normal + Roughness)
# ---------------------------------------------------------------------------

def _stamp_aurebesh_rgb(
    img,
    text: str,
    box: tuple[int, int, int, int],
    color: tuple[int, int, int],
    glow: float = 0.22,
    stroke: float = 0.095,
    max_rgb: int = 204,
) -> None:
    from PIL import Image, ImageFilter

    bns = _ensure_aurebesh_glyphs()
    x0, y0, x1, y1 = box
    bw, bh = max(8, x1 - x0), max(6, y1 - y0)
    mask = bns.render_aurebesh_text(bh, bw, text, 0.02, 0.98, 0.08, 0.92, stroke_frac=stroke)
    if glow > 0.0:
        m_img = Image.fromarray(np.clip(mask * 255.0, 0, 255).astype(np.uint8), mode="L")
        g_arr = np.asarray(m_img.filter(ImageFilter.GaussianBlur(radius=1.4)), dtype=np.float32) / 255.0
        alpha = np.clip(mask + g_arr * glow, 0.0, 1.0)
    else:
        alpha = mask
    crop = np.asarray(img.crop((x0, y0, x1, y1)), dtype=np.float32)
    col = np.array(color, dtype=np.float32)[None, None, :]
    blended = np.clip(crop * (1.0 - alpha[:, :, None] * 0.78) + col * alpha[:, :, None], 0.0, float(max_rgb))
    img.paste(Image.fromarray(blended.astype(np.uint8), mode="RGB"), (x0, y0))


def _save_pbr_triplet(
    out_dir: Path,
    stem: str,
    rgb: np.ndarray,
    height: np.ndarray,
    rough_base: float,
    wear: np.ndarray,
    ao: np.ndarray,
    normal_strength: float = 3.2,
    max_rgb: int = 202,
    resize_to: tuple[int, int] | None = None,
) -> tuple[Path, Path, Path]:
    from PIL import Image, ImageFilter

    bns = _ensure_aurebesh_glyphs()
    out_dir.mkdir(parents=True, exist_ok=True)
    alb_p = out_dir / f"{stem}_albedo.png"
    nrm_p = out_dir / f"{stem}_normal.png"
    rgh_p = out_dir / f"{stem}_rough.png"

    alb_img = Image.fromarray(np.clip(rgb, 0.0, float(max_rgb)).astype(np.uint8), mode="RGB")

    # Normal map (glTF OpenGL +Y normal tangent space)
    h_u8 = np.clip(height * 255.0, 0, 255).astype(np.uint8)
    h_s = np.asarray(Image.fromarray(h_u8, "L").filter(ImageFilter.GaussianBlur(radius=0.8)), dtype=np.float32) / 255.0
    nrm = bns.height_to_normal(h_s, strength=normal_strength)
    nrm_img = Image.fromarray(np.clip(nrm * 255.0, 0, 255).astype(np.uint8), mode="RGB")

    # Roughness: cavities/oil grime matte (high rough), worn bare metal slightly smoother
    rgh = np.clip(rough_base - wear * 0.24 + (1.0 - ao) * 0.22, 0.24, 0.94)
    rgh_img = Image.fromarray(np.clip(rgh * 255.0, 0, 255).astype(np.uint8), mode="L")

    if resize_to is not None:
        alb_img = alb_img.resize(resize_to, Image.Resampling.LANCZOS)
        nrm_img = nrm_img.resize(resize_to, Image.Resampling.LANCZOS)
        rgh_img = rgh_img.resize(resize_to, Image.Resampling.LANCZOS)

    alb_img.save(alb_p, compress_level=6)
    nrm_img.save(nrm_p, compress_level=6)
    rgh_img.save(rgh_p, compress_level=6)
    return alb_p, nrm_p, rgh_p


def generate_all_textures(tex_dir: Path, tunnel_shot: Path | None = None) -> dict[str, Path]:
    """Synthesizes all bloom-safe 2K/1K PBR textures for pr_swoop_paddock.glb & pr_swp_monitor.glb."""
    from PIL import Image, ImageDraw, ImageEnhance, ImageFilter
    from build_ebon_hawk_interior import (
        _brushed_metal_field,
        _draw_bevel_rect_h,
        _draw_bolt_h,
        _shade_height_metal,
    )

    _ensure_aurebesh_glyphs()
    tex_dir.mkdir(parents=True, exist_ok=True)
    paths: dict[str, Path] = {}

    # ------------------------------------------------------------------
    # 1. Paddock Hangar Launch Deck (`2048x2048`, planar-mapped X=-9..+9, Y=+12..-12)
    #    u = (X + 9.0) / 18.0   (0.0 = back wall X=-9, 0.444 = pit line X=-1, 1.0 = right barrier X=+9)
    #    v = (12.0 - Y) / 24.0  (0.0 = start line Y=+12 [top], 1.0 = rear Y=-12 [bottom])
    # ------------------------------------------------------------------
    S = 2048
    h_img = Image.new("L", (S, S), 146)
    dr = ImageDraw.Draw(h_img)

    # 12x16 bolted modular Republic durasteel floor slabs
    cols, rows = 12, 16
    cw, ch = S // cols, S // rows
    for c in range(cols):
        for r in range(rows):
            x0, y0 = c * cw, r * ch
            x1, y1 = x0 + cw, y0 + ch
            dr.rectangle([x0, y0, x1, y1], fill=54)
            pv = 148 if (c + r) % 2 == 0 else 138
            dr.rectangle([x0 + 4, y0 + 4, x1 - 4, y1 - 4], fill=pv)
            dr.rectangle([x0 + 12, y0 + 12, x1 - 12, y1 - 12], outline=118, width=2)
            for bx in (x0 + 18, x1 - 18):
                for by in (y0 + 18, y1 - 18):
                    _draw_bolt_h(dr, bx, by, 4)

    # Recessed dual industrial drainage/maintenance floor grating pits under the Covered Pit Bay
    # Leaving a crisp solid-steel stencil aisle at u = 0.345..0.425 between grate 2 and the caution stripe!
    for gx0, gx1 in ((int(S * 0.085), int(S * 0.190)), (int(S * 0.235), int(S * 0.335))):
        dr.rectangle([gx0, 96, gx1, S - 96], fill=42)
        dr.rectangle([gx0 + 6, 102, gx1 - 6, S - 102], fill=82)
        for y in range(112, S - 110, 18):
            dr.rectangle([gx0 + 12, y, gx1 - 12, y + 8], fill=168)
        for x in range(gx0 + 36, gx1 - 24, 52):
            dr.rectangle([x, 106, x + 10, S - 106], fill=136)

    # Subtle recessed repulsor-launch alignment rail trenches in the open launch lane (u = 0.56 & 0.86)
    for rx in (int(S * 0.56), int(S * 0.86)):
        dr.rectangle([rx - 14, 180, rx + 14, S - 140], fill=58)
        dr.rectangle([rx - 6, 184, rx + 6, S - 144], fill=124)

    height = np.asarray(h_img, dtype=np.float32) / 255.0
    pat, br, sc_h = _brushed_metal_field(S, S, seed=1101, horizontal=True, scratch_count=920)
    _, _, sc_v = _brushed_metal_field(S, S, seed=1102, horizontal=False, scratch_count=620)
    scratches = np.clip(sc_h + sc_v * 0.7, 0.0, 1.0)
    rgb, ao, wear = _shade_height_metal(
        height, (82.0, 88.0, 94.0), pat, br, scratches, grime_strength=0.42, bevel_strength=0.42, drip_seed=1103, wear_boost=1.25
    )

    # Paint weathered Star Wars swoop pit markings onto the deck (chipped & scuffed!)
    deck_img = Image.fromarray(np.clip(rgb, 0, 200).astype(np.uint8), mode="RGB")
    overlay = Image.new("RGBA", (S, S), (0, 0, 0, 0))
    od = ImageDraw.Draw(overlay)

    # 1. Pit-lane hazard yellow/charcoal diagonal caution bar along X = -1.0 (u = 0.444)
    sx0, sx1 = int(S * 0.432), int(S * 0.458)
    od.rectangle([sx0, 0, sx1, S], fill=(176, 132, 34, 225))
    for y in range(-S, S * 2, 54):
        od.polygon([(sx0, y), (sx1, y + 32), (sx1, y + 58), (sx0, y + 26)], fill=(26, 28, 32, 235))
    od.line([(sx0, 0), (sx0, S)], fill=(22, 24, 28, 240), width=4)
    od.line([(sx1, 0), (sx1, S)], fill=(22, 24, 28, 240), width=4)

    # 2. Burnt-ochre Telos stall perimeter frames dividing the 3 pit stalls (Y = +10..+3.5, +3.5..-3.5, -3.5..-10)
    for y_div in (int(S * 0.354), int(S * 0.646)):
        od.rectangle([int(S * 0.05), y_div - 10, sx0 - 12, y_div + 10], fill=(166, 94, 36, 195))

    # 3. Launch-lane subtle repulsor chevron runway stripes (centered at u = 0.71 -> X = +3.8)
    lx_c = int(S * 0.71)
    for cy in range(440, S - 220, 260):
        pts = [
            (lx_c, cy - 58), (lx_c + 130, cy + 28), (lx_c + 130, cy + 68),
            (lx_c, cy - 18), (lx_c - 130, cy + 68), (lx_c - 130, cy + 28),
        ]
        od.polygon(pts, fill=(142, 148, 154, 135))
        # Subtle burnt-ochre flanking runway line
        od.rectangle([lx_c - 220, cy - 44, lx_c - 208, cy + 96], fill=(164, 96, 38, 165))
        od.rectangle([lx_c + 208, cy - 44, lx_c + 220, cy + 96], fill=(164, 96, 38, 165))

    # 4. Weathered checkered start line near Y = +8.5 (v = 0.145)
    sy0, sy1 = int(S * 0.125), int(S * 0.172)
    sq = (sy1 - sy0) // 2
    for xi in range(int(S * 0.48), int(S * 0.94), sq):
        for row in range(2):
            col = (176, 180, 184, 210) if ((xi // sq + row) % 2 == 0) else (24, 27, 32, 220)
            od.rectangle([xi, sy0 + row * sq, min(xi + sq, int(S * 0.94)), sy0 + (row + 1) * sq], fill=col)

    # 5. Soft blurred oil spills & repulsor exhaust scorch stains (separate Gaussian-blurred layer, ZERO hard ovals!)
    grime_layer = Image.new("RGBA", (S, S), (0, 0, 0, 0))
    gdr_oil = ImageDraw.Draw(grime_layer)
    rng = np.random.default_rng(1108)
    for ox, oy, rx, ry, a in [
        (int(S * 0.22), int(S * 0.43), 140, 210, 74),   # Exile bike stall oil/scorch
        (int(S * 0.27), int(S * 0.75), 125, 180, 68),   # Rival bike stall oil/scorch
        (int(S * 0.71), int(S * 0.36), 150, 340, 52),   # Launch runway thruster scorch
        (int(S * 0.71), int(S * 0.68), 130, 280, 46),
    ]:
        gdr_oil.ellipse([ox - rx, oy - ry, ox + rx, oy + ry], fill=(16, 18, 22, a))
    for _ in range(38):
        cx, cy = int(rng.integers(100, S - 100)), int(rng.integers(100, S - 100))
        rr = int(rng.integers(32, 92))
        gdr_oil.ellipse([cx - rr, cy - rr, cx + rr, cy + rr], fill=(20, 18, 16, int(rng.integers(16, 36))))
    grime_layer = grime_layer.filter(ImageFilter.GaussianBlur(radius=34))

    # Apply realistic micro-chipping to painted stripes using scratches + patina
    ov_arr = np.asarray(overlay, dtype=np.float32)
    chip = np.clip((scratches * 0.65 + np.clip(pat - 0.54, 0.0, 1.0) * 1.3), 0.0, 0.62)
    ov_arr[:, :, 3] *= (1.0 - chip)
    ov_img = Image.fromarray(np.clip(ov_arr, 0, 255).astype(np.uint8), mode="RGBA")
    deck_img = Image.alpha_composite(deck_img.convert("RGBA"), ov_img)
    deck_img = Image.alpha_composite(deck_img, grime_layer).convert("RGB")

    # Upright Aurebesh stall numbers stenciled cleanly onto the solid steel aisle (u = 0.342..0.424)
    for lbl, y_c in [("BAY 01", int(S * 0.24)), ("BAY 02", int(S * 0.50)), ("BAY 03", int(S * 0.78))]:
        _stamp_aurebesh_rgb(deck_img, lbl, (int(S * 0.342), y_c - 18, int(S * 0.424), y_c + 18), (186, 146, 56), glow=0.0, stroke=0.11, max_rgb=196)

    a, n, r = _save_pbr_triplet(tex_dir, "paddock_deck", np.asarray(deck_img, dtype=np.float32), height, 0.64, wear, ao, normal_strength=3.4, max_rgb=198, resize_to=(1024, 1024))
    paths["deck_albedo"], paths["deck_normal"], paths["deck_rough"] = a, n, r

    # ------------------------------------------------------------------
    # 2. Hangar Bulkhead Wall (`2048x1024`, tileable X)
    # ------------------------------------------------------------------
    WH, WW = 1024, 2048
    wh_img = Image.new("L", (WW, WH), 144)
    wdr = ImageDraw.Draw(wh_img)
    # Upper cornice beam (y=0..168) + dark shadow reveal
    wdr.rectangle([0, 0, WW, 152], fill=168)
    wdr.rectangle([0, 152, WW, 174], fill=48)
    # Lower armored kickplate wainscoting (y=792..1024)
    wdr.rectangle([0, 780, WW, 804], fill=46)
    wdr.rectangle([0, 804, WW, WH], fill=174)
    # 8 architectural recessed service bays across 2048px
    bw = WW // 8
    for bi in range(8):
        x0, x1 = bi * bw, (bi + 1) * bw
        wdr.rectangle([x0, 174, x0 + 18, 780], fill=178)
        wdr.rectangle([x0 + 18, 174, x0 + 28, 780], fill=54)
        # Recessed equipment niche with beveled vent louvers & blast door frame
        _draw_bevel_rect_h(wdr, (x0 + 40, 206, x1 - 24, 744), 132, border_val=56, bw=6)
        if bi % 2 == 0:
            # Tall ventilated condenser louver bay
            for ly in range(236, 464, 22):
                wdr.rectangle([x0 + 62, ly, x1 - 46, ly + 10], fill=42)
                wdr.rectangle([x0 + 64, ly + 10, x1 - 48, ly + 16], fill=178)
            _draw_bevel_rect_h(wdr, (x0 + 62, 502, x1 - 46, 708), 160, border_val=64, bw=4)
        else:
            # Split armored service locker panels + recessed diagnostic recess
            _draw_bevel_rect_h(wdr, (x0 + 58, 232, x1 - 42, 470), 162, border_val=60, bw=4)
            _draw_bevel_rect_h(wdr, (x0 + 58, 496, x1 - 42, 712), 148, border_val=58, bw=4)
        for bx in (x0 + 52, x1 - 36):
            for by in (220, 728, 836, 984):
                _draw_bolt_h(wdr, bx, by, 4)

    w_height = np.asarray(wh_img, dtype=np.float32) / 255.0
    w_pat, w_br, w_sc = _brushed_metal_field(WH, WW, seed=1201, horizontal=True, scratch_count=740)
    w_rgb, w_ao, w_wear = _shade_height_metal(
        w_height, (96.0, 102.0, 108.0), w_pat, w_br, w_sc, grime_strength=0.36, bevel_strength=0.44, drip_seed=1205, wear_boost=1.20
    )
    # Darken lower steel kickplate & upper soffit frieze + add crisp straight micro-chipped Republic burnt-ochre livery band!
    w_rgb[804:, :] *= 0.72
    w_rgb[:152, :] *= 0.78
    stripe_mask = np.zeros((WH, WW), dtype=np.float32)
    stripe_mask[724:766, :] = 1.0
    stripe_mask[178:198, :] = 0.85
    chip_w = np.clip((w_sc * 0.7 + np.clip(w_pat - 0.56, 0.0, 1.0) * 1.4), 0.0, 0.58)
    s_eff = stripe_mask * (1.0 - chip_w)
    ochre_col = np.array([174.0, 96.0, 38.0], dtype=np.float32) * (0.82 + 0.28 * w_pat[:, :, None])
    w_rgb = w_rgb * (1.0 - s_eff[:, :, None]) + ochre_col * s_eff[:, :, None]

    # Subtle status telemetry pips inside even bays (bloom-safe!)
    w_img = Image.fromarray(np.clip(w_rgb, 0, 200).astype(np.uint8), mode="RGB")
    w_dr = ImageDraw.Draw(w_img)
    for bi in range(0, 8, 2):
        x0 = bi * bw
        w_dr.rectangle([x0 + 78, 526, x0 + 148, 542], fill=(42, 146, 174))
        w_dr.rectangle([x0 + 158, 526, x0 + 188, 542], fill=(184, 128, 38))
    a, n, r = _save_pbr_triplet(tex_dir, "paddock_wall", np.asarray(w_img, dtype=np.float32), w_height, 0.58, w_wear, w_ao, normal_strength=3.6, max_rgb=200, resize_to=(1024, 512))
    paths["wall_albedo"], paths["wall_normal"], paths["wall_rough"] = a, n, r

    # ------------------------------------------------------------------
    # 3. Structural Gunmetal I-Beam & Rib Steel (`1024x1024`)
    # ------------------------------------------------------------------
    SS = 1024
    sh_img = Image.new("L", (SS, SS), 144)
    sdr = ImageDraw.Draw(sh_img)
    for y in range(0, SS, 128):
        sdr.rectangle([0, y, SS, y + 8], fill=54)
        sdr.rectangle([0, y + 12, SS, y + 22], fill=176)
        for x in range(32, SS, 96):
            _draw_bolt_h(sdr, x, y + 64, 5)
    s_height = np.asarray(sh_img, dtype=np.float32) / 255.0
    s_pat, s_br, s_sc = _brushed_metal_field(SS, SS, seed=1301, horizontal=True, scratch_count=460)
    s_rgb, s_ao, s_wear = _shade_height_metal(
        s_height, (64.0, 70.0, 78.0), s_pat, s_br, s_sc, grime_strength=0.38, bevel_strength=0.45, drip_seed=1304, wear_boost=1.30
    )
    a, n, r = _save_pbr_triplet(tex_dir, "paddock_steel", s_rgb, s_height, 0.50, s_wear, s_ao, normal_strength=3.2, max_rgb=196, resize_to=(512, 512))
    paths["steel_albedo"], paths["steel_normal"], paths["steel_rough"] = a, n, r

    # ------------------------------------------------------------------
    # 3b. Weathered Brushed Republic Brass / Bronze Fittings (`512x512`)
    # ------------------------------------------------------------------
    BS = 512
    bh_img = Image.new("L", (BS, BS), 150)
    bdr = ImageDraw.Draw(bh_img)
    for y in range(0, BS, 128):
        bdr.rectangle([0, y, BS, y + 6], fill=62)
        bdr.rectangle([0, y + 8, BS, y + 14], fill=186)
        for x in range(32, BS, 64):
            _draw_bolt_h(bdr, x, y + 64, 4)
    b_height = np.asarray(bh_img, dtype=np.float32) / 255.0
    b_pat, b_br, b_sc = _brushed_metal_field(BS, BS, seed=1325, horizontal=True, scratch_count=320)
    b_rgb, b_ao, b_wear = _shade_height_metal(
        b_height, (132.0, 96.0, 44.0), b_pat, b_br, b_sc, grime_strength=0.32, bevel_strength=0.45, drip_seed=1328, wear_boost=1.30
    )
    a, n, r = _save_pbr_triplet(tex_dir, "paddock_brass", b_rgb, b_height, 0.42, b_wear, b_ao, normal_strength=2.8, max_rgb=198)
    paths["brass_albedo"], paths["brass_normal"], paths["brass_rough"] = a, n, r

    # ------------------------------------------------------------------
    # 3c. Fresnel Starting-Grid & Telemetry Lens Emissive PBR Triplets (`128x128`)
    # ------------------------------------------------------------------
    bns_mod = _ensure_aurebesh_glyphs()
    GS = 128
    gy_g, gx_g = np.mgrid[0:GS, 0:GS].astype(np.float32) / GS
    g_rim = ((gx_g < 0.08) | (gx_g > 0.92) | (gy_g < 0.08) | (gy_g > 0.92)).astype(np.float32)
    g_flute = 0.5 + 0.5 * np.sin(gy_g * math.tau * 10.0) * (0.7 + 0.3 * np.sin(gx_g * math.tau * 6.0))
    g_h = np.clip(0.42 + 0.18 * g_flute * (1.0 - g_rim) + 0.36 * g_rim, 0.0, 1.0)
    g_nrm_arr = np.clip(bns_mod.height_to_normal(g_h, strength=2.6) * 255.0, 0, 255).astype(np.uint8)
    g_rgh_arr = np.clip((0.18 + 0.38 * g_rim + 0.08 * (1.0 - g_flute)) * 255.0, 0, 255).astype(np.uint8)
    for g_key, g_col in [
        ("grid_red",   (178.0, 38.0, 28.0)),
        ("grid_amber", (192.0, 130.0, 32.0)),
        ("grid_green", (42.0, 174.0, 74.0)),
        ("grid_cyan",  (48.0, 170.0, 196.0)),
    ]:
        mod_g = (0.84 + 0.16 * g_flute) * (1.0 - 0.65 * g_rim)
        g_rgb = np.stack([
            g_col[0] * mod_g + 38.0 * g_rim,
            g_col[1] * mod_g + 42.0 * g_rim,
            g_col[2] * mod_g + 48.0 * g_rim,
        ], axis=-1)
        a_p = tex_dir / f"paddock_{g_key}_albedo.png"
        n_p = tex_dir / f"paddock_{g_key}_normal.png"
        r_p = tex_dir / f"paddock_{g_key}_rough.png"
        Image.fromarray(np.clip(g_rgb, 0, 198).astype(np.uint8), mode="RGB").save(a_p, compress_level=6)
        Image.fromarray(g_nrm_arr, mode="RGB").save(n_p, compress_level=6)
        Image.fromarray(g_rgh_arr, mode="L").save(r_p, compress_level=6)
        paths[f"{g_key}_albedo"], paths[f"{g_key}_normal"], paths[f"{g_key}_rough"] = a_p, n_p, r_p

    # ------------------------------------------------------------------
    # 4. Industrial Safety Yellow/Ochre Engine Hoist Steel (`512x512`)
    # ------------------------------------------------------------------
    HS = 512
    hh_img = Image.new("L", (HS, HS), 146)
    hh_dr = ImageDraw.Draw(hh_img)
    for y in range(0, HS, 128):
        hh_dr.rectangle([0, y, HS, y + 8], fill=54)
        hh_dr.rectangle([0, y + 10, HS, y + 18], fill=186)
        for x in range(32, HS, 64):
            _draw_bolt_h(hh_dr, x, y + 64, 5)
    hh_dr.rectangle([0, HS - 96, HS, HS - 90], fill=62)
    hh = np.asarray(hh_img, dtype=np.float32) / 255.0
    h_pat, h_br, h_sc = _brushed_metal_field(HS, HS, seed=1351, horizontal=True, scratch_count=260)
    h_rgb, h_ao, h_wear = _shade_height_metal(
        hh, (168.0, 124.0, 38.0), h_pat, h_br, h_sc, grime_strength=0.34, bevel_strength=0.38, drip_seed=1352, wear_boost=1.25
    )
    # Hazard diagonal chevrons along lower strip
    h_img_p = Image.fromarray(np.clip(h_rgb, 0, 198).astype(np.uint8), mode="RGB")
    hd = ImageDraw.Draw(h_img_p)
    for x in range(-HS, HS * 2, 64):
        hd.polygon([(x, HS - 92), (x + 28, HS - 92), (x + 56, HS), (x + 28, HS)], fill=(28, 30, 34))
    a, n, r = _save_pbr_triplet(tex_dir, "paddock_hoist", np.asarray(h_img_p, dtype=np.float32), hh, 0.52, h_wear, h_ao, normal_strength=3.0, max_rgb=198)
    paths["hoist_albedo"], paths["hoist_normal"], paths["hoist_rough"] = a, n, r

    # ------------------------------------------------------------------
    # 5. Launch Gantry Backlit Telemetry Header Fascia (`1024x256`, bloom-safe!)
    # ------------------------------------------------------------------
    GW, GH = 1024, 256
    g_img = Image.new("RGB", (GW, GH), (16, 22, 30))
    gdr = ImageDraw.Draw(g_img)
    gdr.rectangle([4, 4, GW - 5, GH - 5], fill=(12, 18, 26), outline=(74, 86, 98), width=6)
    gdr.rectangle([16, 16, GW - 17, GH - 17], fill=(10, 26, 40), outline=(44, 152, 180), width=2)
    # Subtle CRT scanline & coordinate grid
    for y in range(20, GH - 20, 6):
        gdr.line([(20, y), (GW - 20, y)], fill=(14, 34, 52), width=1)
    # Side chevron caution accents (amber-ochre)
    for sx in (36, GW - 88):
        for i in range(3):
            gdr.rectangle([sx + i * 16, 36, sx + i * 16 + 10, GH - 36], fill=(184, 128, 36))
    _stamp_aurebesh_rgb(g_img, "SWOOP CIRCUIT • LAUNCH BAY 01", (112, 42, GW - 112, 144), (196, 148, 48), glow=0.26, stroke=0.10, max_rgb=200)
    _stamp_aurebesh_rgb(g_img, "REPULSOR GRID ARMED • CLEAR RUNWAY", (156, 162, GW - 156, 218), (62, 186, 204), glow=0.22, stroke=0.095, max_rgb=200)
    g_p = tex_dir / "paddock_gantry_sign.png"
    g_img.save(g_p, compress_level=6)
    paths["gantry_sign"] = g_p
    gy_gs, gx_gs = np.mgrid[0:GH, 0:GW].astype(np.float32)
    gs_bez = ((gx_gs < 16) | (gx_gs > GW - 17) | (gy_gs < 16) | (gy_gs > GH - 17)).astype(np.float32)
    gs_h = np.clip(0.45 + 0.36 * gs_bez + 0.04 * np.sin(gy_gs * math.tau / 6.0) * (1.0 - gs_bez), 0.0, 1.0)
    gs_np = tex_dir / "paddock_gantry_sign_normal.png"
    gs_rp = tex_dir / "paddock_gantry_sign_rough.png"
    Image.fromarray(np.clip(bns_mod.height_to_normal(gs_h, strength=2.4) * 255.0, 0, 255).astype(np.uint8), mode="RGB").resize((512, 128), Image.Resampling.LANCZOS).save(gs_np, compress_level=6)
    Image.fromarray(np.clip((0.18 + 0.38 * gs_bez + 0.05 * np.abs(np.sin(gy_gs * 0.5))) * 255.0, 0, 255).astype(np.uint8), mode="L").resize((512, 128), Image.Resampling.LANCZOS).save(gs_rp, compress_level=6)
    paths["gantry_sign_normal"], paths["gantry_sign_rough"] = gs_np, gs_rp

    # ------------------------------------------------------------------
    # 6. Overhead Hangar Recessed Light Diffuser (`512x256`, bloom-safe max <= 202!)
    # ------------------------------------------------------------------
    LW, LH = 512, 256
    l_img = Image.new("RGB", (LW, LH), (34, 38, 44))
    ldr = ImageDraw.Draw(l_img)
    yy, xx = np.mgrid[0:LH, 0:LW].astype(np.float32)
    nx = (xx / LW - 0.5) * 2.0
    ny = (yy / LH - 0.5) * 2.0
    glow = np.exp(-((nx * 0.9) ** 4 + (ny * 1.1) ** 4) * 1.4)
    l_arr = np.zeros((LH, LW, 3), dtype=np.float32)
    l_arr[:, :, 0] = 36.0 + glow * 162.0
    l_arr[:, :, 1] = 40.0 + glow * 154.0
    l_arr[:, :, 2] = 44.0 + glow * 136.0
    l_img = Image.fromarray(np.clip(l_arr, 0, 200).astype(np.uint8), mode="RGB")
    ldr = ImageDraw.Draw(l_img)
    ldr.rectangle([0, 0, LW - 1, LH - 1], outline=(42, 46, 54), width=14)
    for x in range(44, LW - 32, 44):
        ldr.rectangle([x, 12, x + 6, LH - 12], fill=(64, 68, 76))
    l_p = tex_dir / "paddock_light.png"
    l_img.save(l_p, compress_level=6)
    paths["light_tex"] = l_p
    ly_l, lx_l = np.mgrid[0:LH, 0:LW].astype(np.float32)
    l_rib = ((lx_l < 14) | (lx_l > LW - 15) | (ly_l < 14) | (ly_l > LH - 15) | ((lx_l % 44.0) < 6.0)).astype(np.float32)
    l_h = np.clip(0.42 + 0.38 * l_rib + 0.05 * np.sin(ly_l * 0.35) * (1.0 - l_rib), 0.0, 1.0)
    l_np = tex_dir / "paddock_light_normal.png"
    l_rp = tex_dir / "paddock_light_rough.png"
    Image.fromarray(np.clip(bns_mod.height_to_normal(l_h, strength=2.4) * 255.0, 0, 255).astype(np.uint8), mode="RGB").resize((256, 128), Image.Resampling.LANCZOS).save(l_np, compress_level=6)
    Image.fromarray(np.clip((0.18 + 0.38 * l_rib + 0.06 * (1.0 - glow)) * 255.0, 0, 255).astype(np.uint8), mode="L").resize((256, 128), Image.Resampling.LANCZOS).save(l_rp, compress_level=6)
    paths["light_normal"], paths["light_rough"] = l_np, l_rp

    # ------------------------------------------------------------------
    # 7. Swoop Monitor Housing Chassis (`1024x1024` — gunmetal + aged bronze/brass + side tickers)
    # ------------------------------------------------------------------
    MS = 1024
    mh_img = Image.new("L", (MS, MS), 146)
    mdr = ImageDraw.Draw(mh_img)
    for qy in (0, 512):
        for qx in (0, 512):
            mdr.rectangle([qx, qy, qx + 512, qy + 512], fill=58)
            mdr.rectangle([qx + 12, qy + 12, qx + 500, qy + 500], fill=158)
            mdr.rectangle([qx + 28, qy + 28, qx + 484, qy + 484], fill=142)
            # Vent louvers across lower half of side cheek
            for ly in range(qy + 300, qy + 448, 22):
                mdr.rectangle([qx + 54, ly, qx + 458, ly + 10], fill=44)
                mdr.rectangle([qx + 56, ly + 10, qx + 456, ly + 16], fill=176)
            for bx in (qx + 38, qx + 474):
                for by in (qy + 38, qy + 474):
                    _draw_bolt_h(mdr, bx, by, 6)
    m_height = np.asarray(mh_img, dtype=np.float32) / 255.0
    m_pat, m_br, m_sc = _brushed_metal_field(MS, MS, seed=1401, horizontal=True, scratch_count=420)
    m_rgb, m_ao, m_wear = _shade_height_metal(
        m_height, (76.0, 82.0, 88.0), m_pat, m_br, m_sc, grime_strength=0.35, bevel_strength=0.45, drip_seed=1405, wear_boost=1.25
    )
    # Subtle weathered brass/ochre racing accent trim band across top edge of housing
    m_rgb[36:84, :] = m_rgb[36:84, :] * 0.30 + np.array([156.0, 108.0, 44.0]) * 0.70
    m_rgb[548:596, :] = m_rgb[548:596, :] * 0.30 + np.array([156.0, 108.0, 44.0]) * 0.70
    a, n, r = _save_pbr_triplet(tex_dir, "swpmon_chassis", m_rgb, m_height, 0.48, m_wear, m_ao, normal_strength=3.4, max_rgb=198, resize_to=(512, 512))
    paths["mon_albedo"], paths["mon_normal"], paths["mon_rough"] = a, n, r

    # ------------------------------------------------------------------
    # 8. Swoop Track Live Broadcast & Split-Timing CRT Screen (`1024x768`, bloom-safe <= 204!)
    # ------------------------------------------------------------------
    SW, SH = 1024, 768
    scr = Image.new("RGB", (SW, SH), (10, 22, 34))

    # Left 68% viewport: Live Swoop Track Tunnel Camera Feed (from real 211tel capture if present,
    # else clean-room procedural Telos orange-ring swoop tunnel broadcast!)
    vw0, vh0, vw1, vh1 = 22, 92, 694, 658
    vw, vh = vw1 - vw0, vh1 - vh0
    if tunnel_shot is not None and tunnel_shot.exists():
        raw = Image.open(tunnel_shot).convert("RGB")
        # Crop cleanly out of 1280x720 avoiding KOTOR HUD corners (top-right / bottom-left icons)
        rw, rh = raw.size
        crop = raw.crop((int(rw * 0.10), int(rh * 0.08), int(rw * 0.88), int(rh * 0.86)))
        feed = crop.resize((vw, vh), Image.Resampling.LANCZOS)
        feed = ImageEnhance.Contrast(ImageEnhance.Sharpness(feed).enhance(1.35)).enhance(1.16)
        farr = np.asarray(feed, dtype=np.float32) / 255.0
    else:
        # Clean-room procedural Telos orange-ring swoop tunnel perspective
        yy, xx = np.mgrid[0:vh, 0:vw].astype(np.float32)
        ux = (xx / vw - 0.5) * 2.0
        uy = (yy / vh - 0.45) * 2.0
        rad = np.sqrt(ux * ux * 0.6 + uy * uy * 1.1)
        farr = np.zeros((vh, vw, 3), dtype=np.float32)
        farr[:, :, 0] = 0.08 + 0.18 * np.exp(-rad * 1.4)
        farr[:, :, 1] = 0.16 + 0.28 * np.exp(-rad * 1.2)
        farr[:, :, 2] = 0.24 + 0.34 * np.exp(-rad * 1.1)
        for rr in (0.18, 0.34, 0.54, 0.78):
            ring = np.exp(-(((rad - rr) / 0.025) ** 2))
            farr[:, :, 0] += ring * 0.78
            farr[:, :, 1] += ring * 0.46
            farr[:, :, 2] += ring * 0.10
        farr = np.clip(farr, 0.0, 1.0)

    # Apply crisp 3951 BBY broadcast CRT phosphor grade + scanlines + vignette (keep orange rings vibrant!)
    yy, xx = np.mgrid[0:vh, 0:vw].astype(np.float32)
    scan = 1.0 - 0.14 * (0.5 + 0.5 * np.cos(yy * (math.tau / 3.0)))
    nx = (xx / max(1, vw - 1)) * 2.0 - 1.0
    ny = (yy / max(1, vh - 1)) * 2.0 - 1.0
    vig = np.clip(1.0 - 0.26 * ((nx * nx * 0.65 + ny * ny * 0.65) ** 1.3), 0.58, 1.0)
    farr = np.clip(farr * scan[:, :, None] * vig[:, :, None] * 196.0, 8.0, 198.0)
    scr.paste(Image.fromarray(farr.astype(np.uint8), mode="RGB"), (vw0, vh0))

    sdr = ImageDraw.Draw(scr, "RGBA")
    # Outer CRT frame & dark HUD bars
    sdr.rectangle([0, 0, SW, 84], fill=(10, 18, 28, 245))
    sdr.line([(0, 84), (SW, 84)], fill=(54, 184, 206, 235), width=3)
    sdr.rectangle([0, 668, SW, SH], fill=(10, 18, 28, 245))
    sdr.line([(0, 668), (SW, 668)], fill=(54, 184, 206, 210), width=2)
    # Viewport frame + subtle target brackets + live broadcast dot
    sdr.rectangle([vw0, vh0, vw1, vh1], outline=(58, 186, 208, 220), width=3)
    for bx, by, dx, dy in [
        (vw0 + 16, vh0 + 16, 26, 26), (vw1 - 16, vh0 + 16, -26, 26),
        (vw0 + 16, vh1 - 16, 26, -26), (vw1 - 16, vh1 - 16, -26, -26),
    ]:
        sdr.line([(bx, by), (bx + dx, by)], fill=(198, 152, 54, 185), width=2)
        sdr.line([(bx, by), (bx, by + dy)], fill=(198, 152, 54, 185), width=2)
    # Crimson LIVE dot in top-left header
    sdr.ellipse([24, 26, 54, 56], fill=(198, 44, 32, 245))
    sdr.ellipse([30, 32, 42, 44], fill=(204, 156, 140, 200))

    # Right 30% Leaderboard & Booster Telemetry Panel (x = 710..1002, y = 92..658)
    px0, py0, px1, py1 = 710, 92, 1002, 658
    sdr.rectangle([px0, py0, px1, py1], fill=(8, 24, 40, 245), outline=(48, 166, 192, 220), width=2)
    sdr.rectangle([px0 + 8, py0 + 8, px1 - 8, py0 + 54], fill=(18, 46, 72, 240))
    # 3 Race Leaderboard rows
    rows_data = [
        ("01 SYLANA", "0:38.00", (198, 152, 48), 0.94),
        ("02 KREX", "0:41.00", (64, 190, 204), 0.82),
        ("03 TEEVON", "0:44.00", (54, 166, 156), 0.72),
    ]
    for idx, (rname, rtime, rcol, frac) in enumerate(rows_data):
        ry = py0 + 72 + idx * 104
        sdr.rectangle([px0 + 12, ry, px1 - 12, ry + 88], fill=(12, 32, 52, 235), outline=(38, 118, 146, 200), width=2)
        # Progress / speed bar at bottom of row
        bw_bar = int((px1 - px0 - 40) * frac)
        sdr.rectangle([px0 + 20, ry + 64, px1 - 20, ry + 78], fill=(14, 44, 68, 255))
        sdr.rectangle([px0 + 20, ry + 64, px0 + 20 + bw_bar, ry + 78], fill=(*rcol, 240))

    # Bottom-right Repulsor & Boost Segmented Equalizer Bars
    ey0 = py0 + 402
    sdr.rectangle([px0 + 12, ey0, px1 - 12, py1 - 12], fill=(10, 28, 46, 240), outline=(44, 134, 162, 190), width=2)
    bar_levels = [11, 14, 9, 13, 15, 12, 10, 14]
    for bi, lv in enumerate(bar_levels):
        bx = px0 + 24 + bi * 31
        for si in range(16):
            sy = py1 - 26 - si * 8
            col = (198, 148, 44, 240) if (si >= 12 and si < lv) else ((56, 186, 202, 240) if si < lv else (18, 48, 72, 220))
            sdr.rectangle([bx, sy, bx + 20, sy + 5], fill=col)

    # Stamp crisp upright Canon Aurebesh headers, leaderboard & live split timer (zero missing glyphs!)
    _stamp_aurebesh_rgb(scr, "LIVE • TELOS SWOOP CIRCUIT", (68, 18, 690, 66), (198, 152, 48), glow=0.25, stroke=0.10, max_rgb=202)
    _stamp_aurebesh_rgb(scr, "00:38.00", (726, 18, 996, 66), (72, 198, 204), glow=0.25, stroke=0.10, max_rgb=204)
    _stamp_aurebesh_rgb(scr, "LEADERBOARD", (px0 + 18, py0 + 16, px1 - 18, py0 + 48), (198, 162, 66), glow=0.18, stroke=0.095, max_rgb=202)
    for idx, (rname, rtime, rcol, _) in enumerate(rows_data):
        ry = py0 + 72 + idx * 104
        _stamp_aurebesh_rgb(scr, rname, (px0 + 20, ry + 8, px1 - 20, ry + 34), rcol, glow=0.18, stroke=0.095, max_rgb=202)
        _stamp_aurebesh_rgb(scr, rtime, (px0 + 20, ry + 36, px0 + 176, ry + 58), (186, 192, 196), glow=0.12, stroke=0.095, max_rgb=200)
    _stamp_aurebesh_rgb(scr, "SECTOR 01 • SPEED 482 KPH • TRACK CLEAR", (26, 686, 730, 744), (66, 192, 204), glow=0.22, stroke=0.095, max_rgb=202)
    _stamp_aurebesh_rgb(scr, "PIT BAY OPEN", (754, 686, 998, 744), (72, 194, 114), glow=0.22, stroke=0.095, max_rgb=200)

    # Resample 1024x768 broadcast image cleanly to 1024x1024 POT (exact 4:3 screen quad preserves aspect!)
    scr_pot = scr.resize((1024, 1024), Image.Resampling.LANCZOS)
    scr_p = tex_dir / "swpmon_screen.png"
    scr_pot.save(scr_p, compress_level=6)
    paths["mon_screen"] = scr_p
    MS_N = 512
    sy_m, sx_m = np.mgrid[0:MS_N, 0:MS_N].astype(np.float32) / MS_N
    ms_bez = ((sx_m < 0.025) | (sx_m > 0.975) | (sy_m < 0.025) | (sy_m > 0.975)).astype(np.float32)
    ms_h = np.clip(0.45 + 0.36 * ms_bez + 0.03 * np.sin(sy_m * MS_N * math.pi) * (1.0 - ms_bez), 0.0, 1.0)
    ms_np = tex_dir / "swpmon_screen_normal.png"
    ms_rp = tex_dir / "swpmon_screen_rough.png"
    Image.fromarray(np.clip(bns_mod.height_to_normal(ms_h, strength=2.4) * 255.0, 0, 255).astype(np.uint8), mode="RGB").save(ms_np, compress_level=6)
    Image.fromarray(np.clip((0.16 + 0.36 * ms_bez + 0.05 * np.abs(np.sin(sy_m * 128.0))) * 255.0, 0, 255).astype(np.uint8), mode="L").save(ms_rp, compress_level=6)
    paths["mon_screen_normal"], paths["mon_screen_rough"] = ms_np, ms_rp
    return paths


# ---------------------------------------------------------------------------
# Blender 4.5 Geometry Builders (Zero Inverted UVs, Zero Red Backfaces!)
# ---------------------------------------------------------------------------

def _blender_build_all(tex_paths: dict[str, Path], out_models_dir: Path, build_paddock: bool, build_monitor: bool) -> None:
    import bmesh
    import bpy
    from mathutils import Euler, Matrix, Vector

    def reset_scene() -> None:
        bpy.ops.wm.read_factory_settings(use_empty=True)

    def make_pbr_mat(
        name: str,
        albedo_p: Path | None = None,
        normal_p: Path | None = None,
        rough_p: Path | None = None,
        base_color: tuple[float, float, float, float] = (0.35, 0.38, 0.42, 1.0),
        metallic: float = 0.35,
        roughness: float = 0.55,
        emissive_p: Path | None = None,
        emissive_color: tuple[float, float, float] | None = None,
        emissive_strength: float = 0.0,
    ):
        mat = bpy.data.materials.new(name)
        mat.use_nodes = True
        nt = mat.node_tree
        nt.nodes.clear()
        out = nt.nodes.new("ShaderNodeOutputMaterial")
        bsdf = nt.nodes.new("ShaderNodeBsdfPrincipled")
        nt.links.new(bsdf.outputs["BSDF"], out.inputs["Surface"])
        bsdf.inputs["Metallic"].default_value = metallic
        bsdf.inputs["Roughness"].default_value = roughness
        bsdf.inputs["Base Color"].default_value = base_color

        if albedo_p is not None and albedo_p.exists():
            img = bpy.data.images.load(str(albedo_p), check_existing=True)
            img.pack()
            tex = nt.nodes.new("ShaderNodeTexImage")
            tex.image = img
            nt.links.new(tex.outputs["Color"], bsdf.inputs["Base Color"])
        if rough_p is not None and rough_p.exists():
            img = bpy.data.images.load(str(rough_p), check_existing=True)
            img.colorspace_settings.name = "Non-Color"
            img.pack()
            tex = nt.nodes.new("ShaderNodeTexImage")
            tex.image = img
            nt.links.new(tex.outputs["Color"], bsdf.inputs["Roughness"])
        if normal_p is not None and normal_p.exists():
            img = bpy.data.images.load(str(normal_p), check_existing=True)
            img.colorspace_settings.name = "Non-Color"
            img.pack()
            tex = nt.nodes.new("ShaderNodeTexImage")
            tex.image = img
            nmap = nt.nodes.new("ShaderNodeNormalMap")
            nmap.inputs["Strength"].default_value = 0.85
            nt.links.new(tex.outputs["Color"], nmap.inputs["Color"])
            nt.links.new(nmap.outputs["Normal"], bsdf.inputs["Normal"])
        if emissive_strength > 0.0:
            bsdf.inputs["Emission Strength"].default_value = emissive_strength
            if emissive_p is not None and emissive_p.exists():
                img = bpy.data.images.load(str(emissive_p), check_existing=True)
                img.pack()
                tex = nt.nodes.new("ShaderNodeTexImage")
                tex.image = img
                nt.links.new(tex.outputs["Color"], bsdf.inputs["Emission Color"])
            elif emissive_color is not None:
                bsdf.inputs["Emission Color"].default_value = (*emissive_color, 1.0)
        return mat

    def ensure_positive_uvs(bm, scale: float = 0.35, deck_planar: bool = False, wall_mat_idx: int = -1, wall_h: float = 4.36) -> None:
        """
        Assigns guaranteed positive-area (non-inverted!) right-handed face-aligned UVs on EVERY
        face of `bm`, so `meshscope info --uv-check` reports strictly 0/N (0.0%) inverted tris!
        """
        uv_layer = bm.loops.layers.uv.verify()
        for f in bm.faces:
            n = f.normal
            if deck_planar and n.z > 0.8:
                # Top deck maps X=[-9..+9] -> u=[0..1], Y=[-12..+12] -> v=[0..1] (start line at Y=+8.5!)
                for loop in f.loops:
                    co = loop.vert.co
                    u = (co.x + 9.0) / 18.0
                    v = (co.y + 12.0) / 24.0
                    loop[uv_layer].uv = (u, v)
            elif wall_mat_idx >= 0 and f.material_index == wall_mat_idx and abs(n.z) < 0.5:
                # Lock architectural wall panels 1:1 from floor Z=0 -> ceiling Z=wall_h (horizontal frieze & ochre band!)
                up = Vector((0.0, 0.0, 1.0))
                t = up.cross(n).normalized()
                for loop in f.loops:
                    co = loop.vert.co
                    loop[uv_layer].uv = (co.dot(t) * 0.125, co.z / wall_h)
            else:
                # Pick orthonormal tangent/bitangent (t, b) such that (t x b) . n > 0 -> guaranteed positive UV winding!
                up = Vector((0.0, 0.0, 1.0)) if abs(n.z) < 0.85 else Vector((0.0, 1.0, 0.0))
                t = up.cross(n)
                if t.length < 1e-6:
                    t = Vector((1.0, 0.0, 0.0))
                else:
                    t.normalize()
                b = n.cross(t)
                b.normalize()
                for loop in f.loops:
                    co = loop.vert.co
                    loop[uv_layer].uv = (co.dot(t) * scale, co.dot(b) * scale)
            # Mathematical verification & auto-fix if any face still has negative signed UV area
            pts = [loop[uv_layer].uv for loop in f.loops]
            area2 = 0.0
            for i in range(1, len(pts) - 1):
                ax, ay = pts[i][0] - pts[0][0], pts[i][1] - pts[0][1]
                bx, by = pts[i + 1][0] - pts[0][0], pts[i + 1][1] - pts[0][1]
                area2 += ax * by - ay * bx
            if area2 < 0.0:
                for loop in f.loops:
                    u, v = loop[uv_layer].uv
                    loop[uv_layer].uv = (-u, v)

    def add_box(bm, x0: float, x1: float, y0: float, y1: float, z0: float, z1: float, mat_idx: int, bevel: float = 0.0, segs: int = 1):
        cx, cy, cz = 0.5 * (x0 + x1), 0.5 * (y0 + y1), 0.5 * (z0 + z1)
        sx, sy, sz = abs(x1 - x0), abs(y1 - y0), abs(z1 - z0)
        ret = bmesh.ops.create_cube(bm, size=1.0)
        verts = ret["verts"]
        for v in verts:
            v.co.x = cx + v.co.x * sx
            v.co.y = cy + v.co.y * sy
            v.co.z = cz + v.co.z * sz
        vset = set(verts)
        faces = [f for f in bm.faces if all(v in vset for v in f.verts)]
        edges = [e for e in bm.edges if all(v in vset for v in e.verts)]
        if bevel > 0.0:
            res = bmesh.ops.bevel(bm, geom=edges, offset=min(bevel, min(sx, sy, sz) * 0.35), segments=segs, affect="EDGES", clamp_overlap=True)
            faces.extend(res["faces"])
        for f in faces:
            if f.is_valid:
                f.material_index = mat_idx
                f.smooth = False
        return faces

    def add_cyl(bm, p0: Vector, p1: Vector, r0: float, r1: float, segs: int, mat_idx: int, smooth: bool = True):
        vec = p1 - p0
        length = vec.length
        if length < 1e-5:
            return
        mid = (p0 + p1) * 0.5
        q = Vector((0.0, 0.0, 1.0)).rotation_difference(vec.normalized())
        mat = Matrix.Translation(mid) @ q.to_matrix().to_4x4()
        ret = bmesh.ops.create_cone(
            bm,
            cap_ends=True,
            cap_tris=False,
            segments=segs,
            radius1=r0,
            radius2=r1,
            depth=length,
            matrix=mat,
        )
        vset = set(ret["verts"])
        for f in bm.faces:
            if all(v in vset for v in f.verts):
                f.material_index = mat_idx
                f.smooth = smooth and (abs(f.normal.dot(vec.normalized())) < 0.85)

    def add_quad_box_uv_face(bm, p0, p1, p2, p3, mat_idx: int):
        """Creates a single outward-facing planar quad with explicit 0..1 upright UVs (bottom-left p0 -> p1 -> p2 -> p3)."""
        vs = [bm.verts.new(Vector(p)) for p in (p0, p1, p2, p3)]
        f = bm.faces.new(vs)
        f.material_index = mat_idx
        f.smooth = False
        uv_layer = bm.loops.layers.uv.verify()
        for loop, uv in zip(f.loops, [(0.0, 0.0), (1.0, 0.0), (1.0, 1.0), (0.0, 1.0)]):
            loop[uv_layer].uv = uv
        return f

    def finalize_and_export(name: str, obj_list: list, out_glb: Path) -> None:
        bpy.context.scene["odyssey_z_up"] = True
        for obj in obj_list:
            obj["odyssey_z_up"] = True
        bpy.ops.object.select_all(action="DESELECT")
        for obj in obj_list:
            obj.select_set(True)
        bpy.context.view_layer.objects.active = obj_list[0]
        out_glb.parent.mkdir(parents=True, exist_ok=True)
        bpy.ops.export_scene.gltf(
            filepath=str(out_glb),
            export_format="GLB",
            use_selection=True,
            export_yup=False,
            export_apply=True,
            export_normals=True,
            export_tangents=True,
            export_materials="EXPORT",
            export_extras=True,
            export_image_format="AUTO",
        )
        print(f"Exported {out_glb} ({out_glb.stat().st_size / 1024:.1f} KB)")

    # ==================================================================
    # ASSET 1: `pr_swoop_paddock.glb` — 3951 BBY Swoop Pit-Stop Garage & Orbital Launch Bay
    # ==================================================================
    if build_paddock:
        reset_scene()
        m_deck = make_pbr_mat("M_Paddock_Deck", tex_paths["deck_albedo"], tex_paths["deck_normal"], tex_paths["deck_rough"], metallic=0.38, roughness=0.62)
        m_wall = make_pbr_mat("M_Paddock_Wall", tex_paths["wall_albedo"], tex_paths["wall_normal"], tex_paths["wall_rough"], metallic=0.32, roughness=0.58)
        m_steel = make_pbr_mat("M_Paddock_Steel", tex_paths["steel_albedo"], tex_paths["steel_normal"], tex_paths["steel_rough"], metallic=0.65, roughness=0.46)
        m_hoist = make_pbr_mat("M_Paddock_Hoist", tex_paths["hoist_albedo"], tex_paths["hoist_normal"], tex_paths["hoist_rough"], metallic=0.42, roughness=0.52)
        m_brass = make_pbr_mat("M_Paddock_Brass", tex_paths["brass_albedo"], tex_paths["brass_normal"], tex_paths["brass_rough"], metallic=0.78, roughness=0.38)
        m_light = make_pbr_mat("M_Paddock_Light", tex_paths["light_tex"], tex_paths["light_normal"], tex_paths["light_rough"], metallic=0.05, roughness=0.40, emissive_p=tex_paths["light_tex"], emissive_strength=0.70)
        m_sign = make_pbr_mat("M_Paddock_Sign", tex_paths["gantry_sign"], tex_paths["gantry_sign_normal"], tex_paths["gantry_sign_rough"], metallic=0.05, roughness=0.35, emissive_p=tex_paths["gantry_sign"], emissive_strength=0.70)
        # Bloom-safe starting-grid countdown lenses (RED / AMBER / GREEN, full PBR!)
        m_red = make_pbr_mat("M_Grid_Red", tex_paths["grid_red_albedo"], tex_paths["grid_red_normal"], tex_paths["grid_red_rough"], metallic=0.12, roughness=0.25, emissive_p=tex_paths["grid_red_albedo"], emissive_strength=0.70)
        m_amb = make_pbr_mat("M_Grid_Amber", tex_paths["grid_amber_albedo"], tex_paths["grid_amber_normal"], tex_paths["grid_amber_rough"], metallic=0.12, roughness=0.25, emissive_p=tex_paths["grid_amber_albedo"], emissive_strength=0.70)
        m_grn = make_pbr_mat("M_Grid_Green", tex_paths["grid_green_albedo"], tex_paths["grid_green_normal"], tex_paths["grid_green_rough"], metallic=0.12, roughness=0.25, emissive_p=tex_paths["grid_green_albedo"], emissive_strength=0.68)
        mats = [m_deck, m_wall, m_steel, m_hoist, m_brass, m_light, m_sign, m_red, m_amb, m_grn]

        # Build deck in its own clean mesh so planar 0..1 floor UVs never fight tiled walls!
        bm_deck = bmesh.new()
        # Flat walkable deck Z = -0.35..0.00 (exact footprint X=-9..+9, Y=-12..+12)
        add_box(bm_deck, -9.0, 9.0, -12.0, 12.0, -0.35, 0.0, 0, bevel=0.0)
        bmesh.ops.recalc_face_normals(bm_deck, faces=bm_deck.faces)
        ensure_positive_uvs(bm_deck, scale=0.25, deck_planar=True)
        bmesh.ops.triangulate(bm_deck, faces=bm_deck.faces)
        me_deck = bpy.data.meshes.new("pr_swoop_deck_mesh")
        bm_deck.to_mesh(me_deck)
        bm_deck.free()
        me_deck.materials.append(m_deck)
        ob_deck = bpy.data.objects.new("pr_swoop_deck", me_deck)
        bpy.context.collection.objects.link(ob_deck)

        # Build main architectural pit-stop structure & launch gantry
        bm = bmesh.new()

        # 1. Armored Deck Edge Curb Skirt & Underside Support Ribs (Z = -0.42..-0.02 outside deck perimeter)
        add_box(bm, -9.18, -8.98, -12.12, 12.12, -0.42, 0.02, 2, bevel=0.04)
        add_box(bm, 8.98, 9.18, -12.12, 12.12, -0.42, 0.02, 2, bevel=0.04)
        add_box(bm, -9.18, 9.18, -12.18, -11.98, -0.42, 0.02, 2, bevel=0.04)
        add_box(bm, -9.18, 9.18, 11.98, 12.18, -0.42, 0.02, 2, bevel=0.04)

        # 2. Covered Pit-Stop Back Bulkhead Wall (X = -9.00..-8.52, Y = -11.35..+11.35, Z = 0..4.35)
        add_box(bm, -9.00, -8.52, -11.35, 11.35, 0.0, 4.35, 1, bevel=0.03)
        # Heavy beveled lower service bumper rail + recessed steel cable tray (X <= -8.28 -> clear of all props!)
        add_box(bm, -8.55, -8.28, -11.2, 11.2, 0.0, 0.34, 2, bevel=0.04)
        # Twin cylindrical insulated fuel/coolant manifold pipes + brass union collars running along upper back wall!
        for pz, pr, pm in [(3.88, 0.11, 2), (3.56, 0.08, 4), (3.30, 0.06, 2)]:
            add_cyl(bm, Vector((-8.36, -11.0, pz)), Vector((-8.36, 11.0, pz)), pr, pr, 14, pm, smooth=True)
            for uy in (-9.0, -4.4, 0.0, 4.4, 9.0):
                add_cyl(bm, Vector((-8.36, uy - 0.12, pz)), Vector((-8.36, uy + 0.12, pz)), pr + 0.035, pr + 0.035, 12, 4 if pm == 2 else 2, smooth=False)

        # 3. Covered Hangar Roof Canopy & Architectural Fascia Valance (X = -9.05..-0.70, Z = 4.32..5.05)
        add_box(bm, -9.05, -0.82, -11.45, 11.45, 4.36, 4.84, 1, bevel=0.06)
        # Beveled dark-steel front overhang fascia + upper mechanical cooling spine
        add_box(bm, -1.42, -0.68, -11.55, 11.55, 4.18, 4.94, 2, bevel=0.08)
        add_box(bm, -7.8, -4.4, -10.6, 10.6, 4.84, 5.26, 2, bevel=0.08)
        # Twin cylindrical roof exhaust scrubbers atop canopy
        for ey in (-6.5, 0.0, 6.5):
            add_cyl(bm, Vector((-6.1, ey - 1.2, 5.36)), Vector((-6.1, ey + 1.2, 5.36)), 0.34, 0.34, 16, 2, smooth=True)

        # 4. Six Chamfered Octagonal Republic Bulkhead Arch Ribs (Y = -10.8, -6.5, -2.2, +2.2, +6.5, +10.8)
        #    Every rib sits strictly between props along the back wall!
        for ry in (-10.8, -6.5, -2.2, 2.2, 6.5, 10.8):
            # Back-wall vertical I-column pilaster (flanges + recessed web)
            add_box(bm, -8.62, -8.08, ry - 0.34, ry + 0.34, 0.0, 4.38, 2, bevel=0.04)
            add_box(bm, -8.16, -7.96, ry - 0.22, ry + 0.22, 0.45, 3.85, 2, bevel=0.03)
            # Signature Star Wars angled knee-brace gusset strut connecting back wall to roof beam
            add_cyl(bm, Vector((-8.06, ry, 3.15)), Vector((-6.85, ry, 4.22)), 0.16, 0.16, 8, 2, smooth=False)
            # Heavy overhead I-beam roof truss rib spanning full covered bay width
            add_box(bm, -8.58, -0.82, ry - 0.24, ry + 0.24, 4.18, 4.38, 2, bevel=0.03)
            add_box(bm, -8.58, -0.82, ry - 0.12, ry + 0.12, 3.98, 4.22, 2, bevel=0.02)
            # Lower flange strip
            add_box(bm, -8.58, -0.82, ry - 0.20, ry + 0.20, 3.94, 4.02, 2, bevel=0.015)

        # 5. Four Heavy Armored Trackside Pit-Lane Stanchion Columns (X = -1.25, Y = -10.8, -3.6, +3.6, +10.8)
        for cy in (-10.8, -3.6, 3.6, 10.8):
            # Chamfered octagonal armored concrete/steel crash plinth base
            add_box(bm, -1.62, -0.86, cy - 0.46, cy + 0.46, 0.0, 0.48, 2, bevel=0.08)
            add_box(bm, -1.52, -0.96, cy - 0.36, cy + 0.36, 0.48, 0.68, 3, bevel=0.04)  # yellow caution collar!
            # Main fluted steel H-column shaft
            add_box(bm, -1.46, -1.02, cy - 0.30, cy + 0.30, 0.68, 4.20, 2, bevel=0.04)
            add_box(bm, -1.54, -0.94, cy - 0.16, cy + 0.16, 0.72, 4.08, 2, bevel=0.03)
            # Upper gusset capital + diagonal knee brace into canopy beam
            add_box(bm, -1.64, -0.84, cy - 0.40, cy + 0.40, 3.74, 4.22, 2, bevel=0.06)
            add_cyl(bm, Vector((-1.32, cy, 3.28)), Vector((-2.35, cy, 4.18)), 0.13, 0.13, 8, 2, smooth=False)
            # Recessed trackside amber pit-bay marker sconce facing +X launch lane
            add_box(bm, -0.96, -0.84, cy - 0.18, cy + 0.18, 2.75, 3.32, 2, bevel=0.02)
            add_box(bm, -0.88, -0.81, cy - 0.12, cy + 0.12, 2.84, 3.24, 8, bevel=0.01)

        # 6. Overhead Hydraulic Engine-Hoist Trolley Gantry inside Pit Bay (X = -5.1, Z = 3.55..4.02,
        #    safely above all bikes & mechanics!)
        add_box(bm, -5.24, -4.96, -9.8, 9.8, 3.84, 4.00, 3, bevel=0.02)  # yellow hoist I-beam rail
        add_box(bm, -5.16, -5.04, -9.8, 9.8, 3.68, 3.86, 3, bevel=0.01)
        add_box(bm, -5.24, -4.96, -9.8, 9.8, 3.62, 3.70, 2, bevel=0.01)
        # Wheeled winch hoist carriage positioned over Exile's Swoop Bike at Y = +1.7
        add_box(bm, -5.42, -4.78, 1.20, 2.20, 3.42, 3.92, 2, bevel=0.04)
        add_cyl(bm, Vector((-5.10, 1.35, 3.56)), Vector((-5.10, 2.05, 3.56)), 0.18, 0.18, 14, 4, smooth=True)
        # Short retracted hoist cable + hook block hanging down to Z = 2.95 (well above 1.9m mechanic!)
        add_cyl(bm, Vector((-5.10, 1.70, 3.42)), Vector((-5.10, 1.70, 2.98)), 0.025, 0.025, 8, 2, smooth=True)
        add_box(bm, -5.22, -4.98, 1.58, 1.82, 2.86, 3.04, 3, bevel=0.03)

        # 7. Recessed Warm-White Hangar Overhead Ceiling Light Banks (5 bays under canopy)
        for ly in (-8.65, -4.35, 0.0, 4.35, 8.65):
            add_box(bm, -6.55, -2.85, ly - 0.66, ly + 0.66, 4.24, 4.38, 2, bevel=0.04)
            add_box(bm, -6.38, -3.02, ly - 0.50, ly + 0.50, 4.20, 4.26, 5, bevel=0.0)

        # 8. End-Wall Alcove Bulkheads enclosing the rear & front of the garage (X = -9.0..-5.3, open walkway > -5.3!)
        for ey in (-11.35, 10.85):
            add_box(bm, -8.98, -5.35, ey, ey + 0.48, 0.0, 4.36, 1, bevel=0.04)
            add_box(bm, -5.52, -5.18, ey - 0.08, ey + 0.56, 0.0, 4.36, 2, bevel=0.04)
            # Subtle armored blast-door trim frame on rear/front end alcove
            add_box(bm, -8.05, -6.05, ey - 0.04, ey + 0.52, 0.0, 2.85, 2, bevel=0.05)

        # 9. Right-Side Armored Trackside Marshal Safety Barrier (X = +8.22..+9.00, Y = -11.4..+11.4,
        #    leaving Marshal at X=+5.2 & Console at X=+6.6 completely unobstructed!)
        add_box(bm, 8.26, 8.98, -11.35, 11.35, 0.0, 1.12, 1, bevel=0.06)
        add_box(bm, 8.16, 9.02, -11.35, 11.35, 1.12, 1.28, 2, bevel=0.04)
        # Safety handrail bar above parapet + heavy bolted trackside buttress posts + amber track beacons
        add_cyl(bm, Vector((8.56, -11.1, 1.54)), Vector((8.56, 11.1, 1.54)), 0.045, 0.045, 10, 2, smooth=True)
        for py in (-10.6, -5.3, 0.0, 5.3, 10.6):
            add_box(bm, 8.08, 9.02, py - 0.34, py + 0.34, 0.0, 1.62, 2, bevel=0.05)
            add_box(bm, 8.04, 8.16, py - 0.14, py + 0.14, 0.84, 1.06, 8, bevel=0.01)  # amber track beacon

        # 10. HERO Sculpted Double-Chord Overhead Starting-Grid Launch Gantry Arch (Y = +9.6..+10.4,
        #     bridging X = -1.2..+8.9, clearance Z >= 4.45 m!)
        # Heavy right-side armored gantry pylon tower (X = +7.95..+8.98, Y = +9.45..+10.45, Z = 0..5.55)
        add_box(bm, 7.92, 9.02, 9.38, 10.52, 0.0, 0.65, 2, bevel=0.08)
        add_box(bm, 8.04, 8.92, 9.52, 10.38, 0.65, 5.45, 2, bevel=0.06)
        add_box(bm, 7.96, 8.96, 9.48, 10.42, 0.65, 0.90, 3, bevel=0.03)  # yellow caution base collar
        # Diagonal knee brace on right pylon into overhead arch
        add_cyl(bm, Vector((8.15, 9.95, 3.65)), Vector((6.95, 9.95, 4.68)), 0.15, 0.15, 8, 2, smooth=False)
        # Double-chord horizontal space-frame truss bridge across the Launch Runway (X = -1.25..+8.85)
        for z_ch in (4.54, 5.26):
            for y_ch in (9.62, 10.28):
                add_cyl(bm, Vector((-1.25, y_ch, z_ch)), Vector((8.85, y_ch, z_ch)), 0.095, 0.095, 10, 2, smooth=True)
        # Diagonal & vertical steel lattice struts connecting top and bottom truss chords!
        for i in range(9):
            x0 = -0.8 + i * 1.02
            x1 = x0 + 1.02
            for y_ch in (9.62, 10.28):
                add_cyl(bm, Vector((x0, y_ch, 4.54)), Vector((x0, y_ch, 5.26)), 0.05, 0.05, 8, 2, smooth=True)
                if i % 2 == 0:
                    add_cyl(bm, Vector((x0, y_ch, 4.54)), Vector((x1, y_ch, 5.26)), 0.045, 0.045, 8, 2, smooth=True)
                else:
                    add_cyl(bm, Vector((x0, y_ch, 5.26)), Vector((x1, y_ch, 4.54)), 0.045, 0.045, 8, 2, smooth=True)
            # Top/bottom cross-ties
            add_cyl(bm, Vector((x0, 9.62, 5.26)), Vector((x0, 10.28, 5.26)), 0.045, 0.045, 8, 2, smooth=True)
            add_cyl(bm, Vector((x0, 9.62, 4.54)), Vector((x0, 10.28, 4.54)), 0.045, 0.045, 8, 2, smooth=True)

        # Hooded RED / AMBER / GREEN Swoop Launch Countdown Light Pods hanging along Y = 9.52 facing -Y!
        for sx, l_mat in [(1.4, 7), (3.6, 8), (5.8, 9)]:
            # Armored housing + sun-visor hood
            add_box(bm, sx - 0.54, sx + 0.54, 9.32, 9.64, 4.46, 5.06, 2, bevel=0.04)
            add_box(bm, sx - 0.56, sx + 0.56, 9.08, 9.36, 4.96, 5.08, 2, bevel=0.02)  # top glare visor
            add_box(bm, sx - 0.56, sx - 0.46, 9.14, 9.36, 4.46, 5.04, 2, bevel=0.01)  # side blinders
            add_box(bm, sx + 0.46, sx + 0.56, 9.14, 9.36, 4.46, 5.04, 2, bevel=0.01)
            # Glowing hooded countdown lens
            add_box(bm, sx - 0.38, sx + 0.38, 9.26, 9.34, 4.58, 4.92, l_mat, bevel=0.02)

        # Armored Backlit Telemetry Header Fascia Box above countdown pods (facing -Y toward launch apron!)
        add_box(bm, 0.40, 6.80, 9.34, 9.66, 5.14, 6.18, 2, bevel=0.05)

        bmesh.ops.recalc_face_normals(bm, faces=bm.faces)
        ensure_positive_uvs(bm, scale=0.28, deck_planar=False, wall_mat_idx=1, wall_h=4.36)

        # Add the dedicated crisp upright Aurebesh header fascia quad on the -Y face (exact 0..1 UVs!)
        # Looking toward +Y from the pit apron, left = -X (0.52), right = +X (6.68), bottom = Z=5.24, top = Z=6.08 ->
        # CCW winding facing -Y is (x0,y,z0) -> (x1,y,z0) -> (x1,y,z1) -> (x0,y,z1) -> normal (0, -1, 0)!
        add_quad_box_uv_face(
            bm,
            (0.52, 9.31, 5.24),
            (6.68, 9.31, 5.24),
            (6.68, 9.31, 6.08),
            (0.52, 9.31, 6.08),
            6,
        )
        bmesh.ops.triangulate(bm, faces=bm.faces)

        me = bpy.data.meshes.new("pr_swoop_paddock_struct_mesh")
        bm.to_mesh(me)
        bm.free()
        for m in mats:
            me.materials.append(m)
        ob_struct = bpy.data.objects.new("pr_swoop_paddock_struct", me)
        bpy.context.collection.objects.link(ob_struct)

        finalize_and_export("pr_swoop_paddock", [ob_deck, ob_struct], out_models_dir / "pr_swoop_paddock.glb")

    # ==================================================================
    # ASSET 2: `pr_swp_monitor.glb` — 3951 BBY Swoop Track Timing & Telemetry Monitor Pod
    # Exact 1:1 bbox parity with vanilla `plc_swpmon01`:
    #   X = [-0.65..+0.94], Y = [-0.52..+0.52], Z = [+0.20..+1.58]
    #   Main tilted curved CRT display facing `-X` (angled 25° downward toward viewers!)
    #   Rear cooling heatsink louvers + articulated ribbed mounting conduit arm on `+X`
    # ==================================================================
    if build_monitor:
        reset_scene()
        m_ch = make_pbr_mat("M_SwpMon_Chassis", tex_paths["mon_albedo"], tex_paths["mon_normal"], tex_paths["mon_rough"], metallic=0.58, roughness=0.46)
        m_dk = make_pbr_mat("M_SwpMon_DarkSteel", tex_paths["steel_albedo"], tex_paths["steel_normal"], tex_paths["steel_rough"], metallic=0.72, roughness=0.42)
        m_br = make_pbr_mat("M_SwpMon_Brass", tex_paths["brass_albedo"], tex_paths["brass_normal"], tex_paths["brass_rough"], metallic=0.82, roughness=0.35)
        m_sc = make_pbr_mat("M_SwpMon_Screen", tex_paths["mon_screen"], tex_paths["mon_screen_normal"], tex_paths["mon_screen_rough"], metallic=0.04, roughness=0.22, emissive_p=tex_paths["mon_screen"], emissive_strength=0.70)
        m_cy = make_pbr_mat("M_SwpMon_CyanLED", tex_paths["grid_cyan_albedo"], tex_paths["grid_cyan_normal"], tex_paths["grid_cyan_rough"], metallic=0.10, roughness=0.25, emissive_p=tex_paths["grid_cyan_albedo"], emissive_strength=0.68)
        m_am = make_pbr_mat("M_SwpMon_AmberLED", tex_paths["grid_amber_albedo"], tex_paths["grid_amber_normal"], tex_paths["grid_amber_rough"], metallic=0.10, roughness=0.25, emissive_p=tex_paths["grid_amber_albedo"], emissive_strength=0.68)
        m_rd = make_pbr_mat("M_SwpMon_RedLED", tex_paths["grid_red_albedo"], tex_paths["grid_red_normal"], tex_paths["grid_red_rough"], metallic=0.10, roughness=0.25, emissive_p=tex_paths["grid_red_albedo"], emissive_strength=0.70)
        mmats = [m_ch, m_dk, m_br, m_sc, m_cy, m_am, m_rd]

        # Build the monitor pod in upright local space first, then tilt 25° downward around Y
        # and translate to exact vanilla center `(X = -0.02, Y = 0.0, Z = 0.78)`!
        tilt_rad = math.radians(-25.0)  # rotates -X downward (-Z) and +Z backward (+X), matching vanilla `rot=(0.98, 0, -0.22, 0)`!
        pod_xform = Matrix.Translation((0.02, 0.0, 0.78)) @ Matrix.Rotation(tilt_rad, 4, "Y")

        bm = bmesh.new()
        # 1. Armored beveled CRT monitor main housing (local X=-0.46..+0.44, Y=-0.51..+0.51, Z=-0.40..+0.42)
        add_box(bm, -0.44, 0.42, -0.50, 0.50, -0.38, 0.40, 0, bevel=0.05, segs=2)
        # Rear tapered heatsink cowling box (+X rear)
        add_box(bm, 0.36, 0.52, -0.40, 0.40, -0.30, 0.32, 1, bevel=0.04)
        # Recessed rear radiator cooling fins on +X back face
        for fz in np.linspace(-0.24, 0.26, 9):
            add_box(bm, 0.48, 0.55, -0.34, 0.34, float(fz) - 0.015, float(fz) + 0.015, 1, bevel=0.005)
        # Heavy front armored screen bezel frame + top glare visor hood on -X front face!
        add_box(bm, -0.52, -0.40, -0.52, 0.52, 0.33, 0.42, 1, bevel=0.025)   # top bezel + visor
        add_box(bm, -0.49, -0.40, -0.52, 0.52, -0.40, -0.31, 1, bevel=0.025) # bottom chin bezel
        add_box(bm, -0.50, -0.40, -0.52, -0.43, -0.36, 0.38, 1, bevel=0.02)  # left frame cheek
        add_box(bm, -0.50, -0.40, 0.43, 0.52, -0.36, 0.38, 1, bevel=0.02)    # right frame cheek
        # Brass accent corner clamps & twin lower status LEDs on the front chin bezel
        for sy in (-0.47, 0.47):
            for sz in (-0.36, 0.37):
                add_box(bm, -0.51, -0.36, sy - 0.04, sy + 0.04, sz - 0.04, sz + 0.04, 2, bevel=0.01)
        for ly, lmat in [(-0.34, 6), (-0.26, 5), (-0.18, 4), (0.28, 4), (0.36, 5)]:
            add_box(bm, -0.505, -0.475, ly - 0.026, ly + 0.026, -0.37, -0.335, lmat, bevel=0.005)

        # Side cheek recessed telemetry status strips & armor ribs (visible on BOTH -Y and +Y sides!)
        for side_s in (-1.0, 1.0):
            y_in = side_s * 0.49
            y_out = side_s * 0.525
            ya, yb = min(y_in, y_out), max(y_in, y_out)
            add_box(bm, -0.32, 0.30, ya, yb, 0.24, 0.33, 2, bevel=0.01)     # brass upper cheek trim
            add_box(bm, -0.28, 0.16, ya, yb, 0.14, 0.20, 4, bevel=0.006)    # cyan side status bar
            add_box(bm, 0.20, 0.30, ya, yb, 0.14, 0.20, 5, bevel=0.006)     # amber side indicator
            add_box(bm, -0.32, 0.30, ya, yb, -0.28, -0.20, 1, bevel=0.01)   # lower bumper rail

        # Upper dorsal receiver hump (iconic silhouette match to vanilla `plc_swpmon01`!)
        add_box(bm, -0.22, 0.28, -0.24, 0.24, 0.38, 0.58, 1, bevel=0.04)
        add_box(bm, -0.18, 0.22, -0.18, 0.18, 0.55, 0.64, 2, bevel=0.02)

        # Assign clean chassis-aligned UVs BEFORE tilting 25° so bolts, seams, louvers & brass trim
        # hug the monitor housing 100% parallel (zero diagonal UV shearing!)
        bmesh.ops.recalc_face_normals(bm, faces=bm.faces)
        ensure_positive_uvs(bm, scale=0.55, deck_planar=False)
        # Transform entire tilted monitor pod into world space
        bmesh.ops.transform(bm, matrix=pod_xform, verts=bm.verts)

        # Build rear wall-mount conduit arm + upper ceiling-hanger yoke in separate bmesh so they get clean world UVs!
        bm_arm = bmesh.new()
        add_cyl(bm_arm, Vector((0.44, 0.0, 0.86)), Vector((0.92, 0.0, 0.86)), 0.13, 0.15, 14, 1, smooth=True)
        for rx in (0.54, 0.64, 0.74, 0.84):
            add_cyl(bm_arm, Vector((rx - 0.025, 0.0, 0.86)), Vector((rx + 0.025, 0.0, 0.86)), 0.165, 0.165, 14, 2 if rx == 0.64 else 1, smooth=False)
        add_box(bm_arm, 0.88, 0.94, -0.24, 0.24, 0.62, 1.10, 1, bevel=0.02)
        add_cyl(bm_arm, Vector((0.18, -0.16, 1.24)), Vector((0.18, -0.16, 1.56)), 0.038, 0.038, 10, 1, smooth=True)
        add_cyl(bm_arm, Vector((0.18, 0.16, 1.24)), Vector((0.18, 0.16, 1.56)), 0.038, 0.038, 10, 1, smooth=True)
        add_box(bm_arm, 0.04, 0.34, -0.24, 0.24, 1.52, 1.58, 1, bevel=0.015)
        bmesh.ops.recalc_face_normals(bm_arm, faces=bm_arm.faces)
        ensure_positive_uvs(bm_arm, scale=0.85, deck_planar=False)
        bmesh.ops.triangulate(bm_arm, faces=bm_arm.faces)

        # 4. Crisp Recessed Glowing Front CRT Broadcast Screen Quad facing `-X` (tilted 25° down!)
        s_pts = [pod_xform @ Vector(p) for p in [
            (-0.445, 0.43, -0.31),
            (-0.445, -0.43, -0.31),
            (-0.445, -0.43, 0.33),
            (-0.445, 0.43, 0.33),
        ]]
        add_quad_box_uv_face(bm, s_pts[0], s_pts[1], s_pts[2], s_pts[3], 3)
        bmesh.ops.triangulate(bm, faces=bm.faces)

        me = bpy.data.meshes.new("pr_swp_monitor_mesh")
        bm.to_mesh(me)
        bm.free()
        for m in mmats:
            me.materials.append(m)
        ob = bpy.data.objects.new("pr_swp_monitor", me)
        bpy.context.collection.objects.link(ob)

        me_arm = bpy.data.meshes.new("pr_swp_monitor_mount_mesh")
        bm_arm.to_mesh(me_arm)
        bm_arm.free()
        for m in mmats:
            me_arm.materials.append(m)
        ob_arm = bpy.data.objects.new("pr_swp_monitor_mount", me_arm)
        bpy.context.collection.objects.link(ob_arm)

        finalize_and_export("pr_swp_monitor", [ob, ob_arm], out_models_dir / "pr_swp_monitor.glb")


def main() -> int:
    # Handle Blender `--` argument separator cleanly
    argv = sys.argv[1:]
    if "--" in argv:
        argv = argv[argv.index("--") + 1 :]

    repo_root = Path(__file__).resolve().parents[2]
    ap = argparse.ArgumentParser(description="Build 3951 BBY Swoop Pit-Stop Garage & Swoop Monitor GLBs")
    ap.add_argument("--textures-only", action="store_true", help="Generate PBR textures without launching Blender")
    ap.add_argument("--skip-textures", action="store_true", help="Reuse pre-generated PBR textures in --tex-dir (no PIL required inside Blender)")
    ap.add_argument("--all", action="store_true", help="Build both pr_swoop_paddock.glb and pr_swp_monitor.glb")
    ap.add_argument("--paddock", action="store_true", help="Build pr_swoop_paddock.glb only")
    ap.add_argument("--monitor", action="store_true", help="Build pr_swp_monitor.glb only")
    ap.add_argument(
        "--tex-dir",
        type=Path,
        default=Path(r"C:\Users\Jack\.gemini\antigravity-cli\brain\1ab5576b-7f01-47d2-a78f-c28d3c2cae39\scratch\swoop_tex"),
    )
    ap.add_argument(
        "--tunnel-shot",
        type=Path,
        default=Path(r"C:\Users\Jack\.gemini\antigravity-cli\brain\1ab5576b-7f01-47d2-a78f-c28d3c2cae39\scratch\211tel_pit_before.png"),
    )
    ap.add_argument(
        "--out-dir",
        type=Path,
        default=repo_root / "pack" / "models",
    )
    args = ap.parse_args(argv)

    if args.skip_textures:
        tex_paths = _expected_tex_paths(args.tex_dir)
        missing = [str(p) for p in tex_paths.values() if not p.exists()]
        if missing:
            raise FileNotFoundError(f"Missing pre-generated textures: {missing}")
        print(f"Reusing {len(tex_paths)} pre-generated PBR textures from {args.tex_dir}")
    else:
        tex_paths = generate_all_textures(args.tex_dir, args.tunnel_shot if args.tunnel_shot.exists() else None)
        print(f"Generated {len(tex_paths)} bloom-safe PBR textures -> {args.tex_dir}")
    if args.textures_only:
        return 0

    do_paddock = args.all or args.paddock or (not args.paddock and not args.monitor)
    do_monitor = args.all or args.monitor or (not args.paddock and not args.monitor)
    _blender_build_all(tex_paths, args.out_dir, do_paddock, do_monitor)
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
