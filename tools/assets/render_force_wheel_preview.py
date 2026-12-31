#!/usr/bin/env python3
"""Render a 4-panel KOTOR II Radial Force Wheel & Compact Bottom-Left Dock QA contact sheet.

Reads authentic 2004 KOTOR II `ip_*` / `ii_*` / `ifrm_*` icons read-only from `swpc_tex_gui.erf`
when a local install is available (falling back to crisp vector glyphs otherwise), matching the
exact `1280 x 720` virtual coordinates, palette, and layout defined in `engine/render/src/force_wheel.rs`.
"""

from __future__ import annotations

import argparse
import math
import os
import struct
import sys
from pathlib import Path
from typing import Dict, List, Optional, Tuple

from PIL import Image, ImageDraw, ImageFont

# Exact virtual canvas constants mirrored 1:1 from engine/render/src/force_wheel.rs
UI_W = 1280
UI_H = 720
WHEEL_CX = 640.0
WHEEL_CY = 368.0
WHEEL_INNER_R = 96.0
WHEEL_OUTER_R = 228.0
TAB_ATTACK_RECT = (446.0, 76.0, 186.0, 34.0)
TAB_BUFF_DEBUFF_RECT = (648.0, 76.0, 186.0, 34.0)
COMPACT_DOCK_ORIGIN = (266.0, 618.0)
COMPACT_DOCK_W = 246.0
COMPACT_DOCK_H = 94.0

# Authentic KOTOR II sea-teal & gold palette (0..255 RGBA)
C_BG_DEEP = (6, 16, 22, 255)
C_TEAL_BORDER = (41, 173, 184, 235)
C_CYAN_HI = (87, 250, 235, 255)
C_GOLD_HI = (250, 214, 87, 255)
C_WHITE_GOLD = (255, 245, 173, 255)
C_TEXT_HI = (240, 255, 250, 255)
C_TEXT_MID = (163, 235, 230, 245)
C_TEXT_DIM = (118, 158, 168, 215)
C_CRIMSON = (245, 77, 77, 255)
C_EMERALD = (46, 220, 158, 255)

SLOT_META = {
    "X":  ("[X]",  (87, 204, 255, 255)),
    "A":  ("[A]",  (77, 240, 143, 255)),
    "B":  ("[B]",  (250, 102, 92, 255)),
    "LT": ("[LT]", (71, 245, 224, 255)),
    "RT": ("[RT]", (204, 143, 255, 255)),
    "Y":  ("[Y]",  (250, 214, 87, 255)),
}

SLOT_ORDER = ["X", "A", "B", "LT", "RT", "Y"]
DOCK_GRID_ORDER = ["LT", "Y", "RT", "X", "A", "B"]

ALIGN_COLORS = {
    "LIGHT": (61, 224, 250, 255),
    "UNIV":  (56, 230, 199, 255),
    "DARK":  (240, 77, 112, 255),
}

ATTACK_SPELLS = [
    {"id": 26, "short": "WAVE",      "dock": "WAVE",   "name": "FORCE WAVE",      "tier": 3, "fp": 25, "align": "UNIV",  "icon": "ip_wave",         "tag": "360 SHOCKWAVE HURLS ALL NEARBY FOES"},
    {"id": 35, "short": "LIGHTNING", "dock": "LIGHTN", "name": "FORCE LIGHTNING", "tier": 2, "fp": 20, "align": "DARK",  "icon": "ip_lightning",    "tag": "ARCING DARK SIDE LIGHTNING CONE"},
    {"id": 9,  "short": "CHOKE",     "dock": "CHOKE",  "name": "FORCE CHOKE",     "tier": 2, "fp": 20, "align": "DARK",  "icon": "ip_choke",        "tag": "TELEKINETIC STRANGLE WEAKENS FOE"},
    {"id": 15, "short": "DRAIN",     "dock": "DRAIN",  "name": "DRAIN LIFE",      "tier": 1, "fp": 25, "align": "DARK",  "icon": "ip_drainlife",    "tag": "SIPHONS VITALITY FROM ONE TARGET"},
    {"id": 49, "short": "THROW",     "dock": "THROW",  "name": "THROW LIGHTSABER","tier": 1, "fp": 20, "align": "UNIV",  "icon": "ip_lsthrow",      "tag": "HURLS SPINNING BLADE AT RANGED FOE"},
    {"id": 12, "short": "D.DROID",   "dock": "D.DRD",  "name": "DISABLE DROID",   "tier": 2, "fp": 15, "align": "LIGHT", "icon": "ip_droiddisable", "tag": "AOE ION PULSE SHUTS DOWN DROIDS"},
]

BUFF_DEBUFF_SPELLS = [
    {"id": 37, "short": "M.SPEED",  "dock": "M.SPD",  "name": "MASTER SPEED",   "tier": 3, "fp": 25, "align": "UNIV",  "icon": "ip_masterspeed",   "tag": "+2 EXTRA ATTACKS AND MAX VELOCITY"},
    {"id": 28, "short": "HEAL",     "dock": "HEAL",   "name": "HEAL",           "tier": 2, "fp": 30, "align": "LIGHT", "icon": "ip_heal",          "tag": "HEALS PARTY AND CLEARS POISON"},
    {"id": 33, "short": "K.VALOR",  "dock": "K.VAL",  "name": "KNIGHT VALOR",   "tier": 2, "fp": 25, "align": "LIGHT", "icon": "ip_knightmind",    "tag": "+3 ALL ATTRIBUTES AND POISON IMMUNITY"},
    {"id": 24, "short": "SHIELD",   "dock": "SHIELD", "name": "FORCE SHIELD",   "tier": 2, "fp": 20, "align": "LIGHT", "icon": "ip_shield",        "tag": "+4 DEFENSE AND SAVES FORCE WARD"},
    {"id": 42, "short": "E.RESIST", "dock": "E.RES",  "name": "ENERGY RESIST",  "tier": 1, "fp": 20, "align": "UNIV",  "icon": "ip_resistenergy1", "tag": "ABSORBS ENERGY AND ELEMENTAL HITS"},
    {"id": 29, "short": "STASIS",   "dock": "STASIS", "name": "STASIS",         "tier": 2, "fp": 25, "align": "LIGHT", "icon": "ip_hold",          "tag": "LOCKS TARGET IN FORCE IMMOBILITY"},
    {"id": 16, "short": "FEAR",     "dock": "FEAR",   "name": "FEAR",           "tier": 1, "fp": 15, "align": "DARK",  "icon": "ip_fear",          "tag": "TERRIFIES ONE FOE IN PLACE"},
    {"id": 19, "short": "BREACH",   "dock": "BREACH", "name": "FORCE BREACH",   "tier": 2, "fp": 30, "align": "UNIV",  "icon": "ip_breach",        "tag": "SHATTERS ALL ENEMY FORCE PROTECTIONS"},
]

SPELLS_BY_ID = {s["id"]: s for s in ATTACK_SPELLS + BUFF_DEBUFF_SPELLS}


def load_font(size: int, bold: bool = False) -> ImageFont.FreeTypeFont | ImageFont.ImageFont:
    candidates = [
        r"C:\Windows\Fonts\consolab.ttf" if bold else r"C:\Windows\Fonts\consola.ttf",
        r"C:\Windows\Fonts\segoeuib.ttf" if bold else r"C:\Windows\Fonts\segoeui.ttf",
        r"C:\Windows\Fonts\arialbd.ttf" if bold else r"C:\Windows\Fonts\arial.ttf",
    ]
    for p in candidates:
        if os.path.isfile(p):
            try:
                return ImageFont.truetype(p, size)
            except OSError:
                pass
    return ImageFont.load_default()


def decode_rgb565(c: int) -> Tuple[int, int, int]:
    r = ((c >> 11) & 0x1F) * 255 // 31
    g = ((c >> 5) & 0x3F) * 255 // 63
    b = (c & 0x1F) * 255 // 31
    return r, g, b


def decode_dxt5(data: bytes, w: int, h: int) -> Image.Image:
    out = bytearray(w * h * 4)
    bw = max(1, (w + 3) // 4)
    bh = max(1, (h + 3) // 4)
    pos = 0
    for by in range(bh):
        for bx in range(bw):
            if pos + 16 > len(data):
                break
            a0, a1 = data[pos], data[pos + 1]
            abits = int.from_bytes(data[pos + 2 : pos + 8], "little")
            alphas = [a0, a1, 0, 0, 0, 0, 0, 0]
            if a0 > a1:
                for k in range(6):
                    alphas[2 + k] = ((6 - k) * a0 + (1 + k) * a1) // 7
            else:
                for k in range(4):
                    alphas[2 + k] = ((4 - k) * a0 + (1 + k) * a1) // 5
                alphas[6] = 0
                alphas[7] = 255
            c0, c1, cbits = struct.unpack_from("<HHI", data, pos + 8)
            r0, g0, b0 = decode_rgb565(c0)
            r1, g1, b1 = decode_rgb565(c1)
            cols = [
                (r0, g0, b0),
                (r1, g1, b1),
                ((2 * r0 + r1) // 3, (2 * g0 + g1) // 3, (2 * b0 + b1) // 3),
                ((r0 + 2 * r1) // 3, (g0 + 2 * g1) // 3, (b0 + 2 * b1) // 3),
            ]
            pos += 16
            for py in range(4):
                for px in range(4):
                    x, y = bx * 4 + px, by * 4 + py
                    if x >= w or y >= h:
                        continue
                    idx = py * 4 + px
                    a = alphas[(abits >> (3 * idx)) & 0x7]
                    r, g, b = cols[(cbits >> (2 * idx)) & 0x3]
                    o = (y * w + x) * 4
                    out[o : o + 4] = bytes((r, g, b, a))
    img = Image.frombytes("RGBA", (w, h), bytes(out))
    return img.transpose(Image.Transpose.FLIP_TOP_BOTTOM)


def load_retail_icons() -> Dict[str, Image.Image]:
    """Read-only load of authentic KOTOR II GUI icons from swpc_tex_gui.erf."""
    icons: Dict[str, Image.Image] = {}
    candidates = [
        Path(r"C:\Program Files (x86)\Steam\steamapps\common\Knights of the Old Republic II"),
        Path(r"C:\Program Files\Steam\steamapps\common\Knights of the Old Republic II"),
    ]
    game_dir = next((p for p in candidates if (p / "TexturePacks" / "swpc_tex_gui.erf").is_file()), None)
    if game_dir is None:
        return icons
    want = {s["icon"] for s in ATTACK_SPELLS + BUFF_DEBUFF_SPELLS} | {
        "ii_medeqpmnt_001", "ifrm_saber03", "ifrm_force02", "ii_trapkit_001",
    }
    ed = (game_dir / "TexturePacks" / "swpc_tex_gui.erf").read_bytes()
    entry_cnt, _off_loc, off_key, off_res = struct.unpack_from("<4I", ed, 16)
    for i in range(entry_cnt):
        rr = ed[off_key + i * 24 : off_key + i * 24 + 16].rstrip(b"\x00").decode("latin1").lower()
        if rr not in want:
            continue
        off, sz = struct.unpack_from("<2I", ed, off_res + i * 8)
        raw = ed[off : off + sz]
        if len(raw) < 128:
            continue
        data_sz, _alpha, w, h, enc, _mips = struct.unpack_from("<IfHHBB", raw, 0)
        pix = raw[128:]
        try:
            if data_sz == 0 and enc == 4 and len(pix) >= w * h * 4:
                img = Image.frombytes("RGBA", (w, h), pix[: w * h * 4])
                icons[rr] = img.transpose(Image.Transpose.FLIP_TOP_BOTTOM)
            elif data_sz > 0 and enc == 4:
                icons[rr] = decode_dxt5(pix[:data_sz], w, h)
        except Exception:
            pass
    return icons


def chamfer_poly(x: float, y: float, w: float, h: float, c: float) -> List[Tuple[float, float]]:
    c = min(c, w * 0.4, h * 0.4)
    return [
        (x + c, y), (x + w - c, y),
        (x + w, y + c), (x + w, y + h - c),
        (x + w - c, y + h), (x + c, y + h),
        (x, y + h - c), (x, y + c),
    ]


def draw_chamfer_box(
    draw: ImageDraw.ImageDraw,
    rect: Tuple[float, float, float, float],
    chamfer: float,
    fill: Tuple[int, int, int, int],
    outline: Optional[Tuple[int, int, int, int]] = None,
    width: int = 2,
) -> None:
    x, y, w, h = rect
    pts = chamfer_poly(x, y, w, h, chamfer)
    draw.polygon(pts, fill=fill)
    if outline:
        for i in range(len(pts)):
            draw.line([pts[i], pts[(i + 1) % len(pts)]], fill=outline, width=width)


def draw_arc_sector_poly(
    draw: ImageDraw.ImageDraw,
    cx: float,
    cy: float,
    r_in: float,
    r_out: float,
    a0: float,
    a1: float,
    fill: Tuple[int, int, int, int],
    segs: int = 24,
) -> None:
    outer = [(cx + math.cos(a0 + (a1 - a0) * i / segs) * r_out, cy + math.sin(a0 + (a1 - a0) * i / segs) * r_out) for i in range(segs + 1)]
    inner = [(cx + math.cos(a1 - (a1 - a0) * i / segs) * r_in, cy + math.sin(a1 - (a1 - a0) * i / segs) * r_in) for i in range(segs + 1)]
    draw.polygon(outer + inner, fill=fill)


def draw_ring_circle(
    draw: ImageDraw.ImageDraw,
    cx: float,
    cy: float,
    r: float,
    outline: Tuple[int, int, int, int],
    width: int = 2,
) -> None:
    draw.ellipse([cx - r, cy - r, cx + r, cy + r], outline=outline, width=width)


def paste_icon(
    canvas: Image.Image,
    draw: ImageDraw.ImageDraw,
    icons: Dict[str, Image.Image],
    resref: str,
    box: Tuple[int, int, int, int],
    fallback_col: Tuple[int, int, int, int],
) -> None:
    x, y, w, h = box
    if resref in icons:
        ic = icons[resref].resize((w, h), Image.Resampling.LANCZOS)
        canvas.alpha_composite(ic, (x, y))
    else:
        cx, cy = x + w / 2, y + h / 2
        r = min(w, h) * 0.34
        draw.ellipse([cx - r, cy - r, cx + r, cy + r], outline=fallback_col, width=2)
        draw.polygon([(cx, cy - r), (cx + r * 0.4, cy), (cx, cy + r), (cx - r * 0.4, cy)], fill=fallback_col)


def draw_centered_text(
    draw: ImageDraw.ImageDraw,
    cx: float,
    y: float,
    text: str,
    font: ImageFont.FreeTypeFont | ImageFont.ImageFont,
    fill: Tuple[int, int, int, int],
    shadow: bool = True,
) -> None:
    bbox = draw.textbbox((0, 0), text, font=font)
    tw = bbox[2] - bbox[0]
    tx = cx - tw / 2
    if shadow:
        draw.text((tx + 1, y + 1), text, font=font, fill=(0, 0, 0, 220))
    draw.text((tx, y), text, font=font, fill=fill)


def make_scene_backdrop() -> Image.Image:
    """Subtle atmospheric Telos coastal twilight backdrop so translucent KOTOR II glass reads clearly."""
    img = Image.new("RGBA", (UI_W, UI_H), C_BG_DEEP)
    draw = ImageDraw.Draw(img, "RGBA")
    for y in range(UI_H):
        t = y / UI_H
        r = int(12 + 16 * (1.0 - t))
        g = int(28 + 38 * (1.0 - t) * (0.5 + 0.5 * math.sin(t * math.pi)))
        b = int(38 + 44 * (1.0 - t))
        draw.line([(0, y), (UI_W, y)], fill=(r, g, b, 255))
    # Subtle coastal horizon silhouette + shield glow lines
    draw.polygon([(0, 470), (220, 420), (540, 455), (860, 415), (1280, 445), (1280, 720), (0, 720)], fill=(14, 30, 34, 230))
    draw.rectangle([0, 0, UI_W, UI_H], fill=(2, 8, 12, 138))
    return img


def render_wheel_panel(
    icons: Dict[str, Image.Image],
    page: str,
    highlighted_idx: Optional[int],
    prepared: Dict[str, int],
    assign_flash_slot: Optional[str] = None,
    aim_dir: Optional[Tuple[float, float]] = None,
    banner_title: str = "",
) -> Image.Image:
    img = make_scene_backdrop()
    draw = ImageDraw.Draw(img, "RGBA")

    f_tab = load_font(15, bold=True)
    f_hub_sm = load_font(11, bold=True)
    f_hub_title = load_font(18, bold=True)
    f_hub_sub = load_font(12, bold=True)
    f_wedge = load_font(12, bold=True)
    f_badge = load_font(11, bold=True)
    f_strip = load_font(11, bold=True)
    f_hint = load_font(11, bold=False)
    f_banner = load_font(14, bold=True)

    # Top panel label ribbon
    draw_chamfer_box(draw, (14, 12, 610, 28), 5, (8, 28, 36, 230), C_TEAL_BORDER, 1)
    draw.text((26, 18), banner_title, font=f_banner, fill=C_GOLD_HI)

    # Outer holographic rings
    draw.ellipse([WHEEL_CX - WHEEL_OUTER_R - 36, WHEEL_CY - WHEEL_OUTER_R - 36, WHEEL_CX + WHEEL_OUTER_R + 36, WHEEL_CY + WHEEL_OUTER_R + 36], fill=(16, 98, 102, 24))
    draw_ring_circle(draw, WHEEL_CX, WHEEL_CY, WHEEL_OUTER_R + 13, (56, 210, 204, 88), 2)
    draw_ring_circle(draw, WHEEL_CX, WHEEL_CY, WHEEL_OUTER_R + 4.5, (52, 214, 204, 150), 2)
    draw_ring_circle(draw, WHEEL_CX, WHEEL_CY, WHEEL_INNER_R - 3, (52, 214, 204, 175), 2)

    # 4 cardinal gold ticks
    for k in range(4):
        ang = -math.pi / 2 + k * math.pi / 2
        p0 = (WHEEL_CX + math.cos(ang) * (WHEEL_OUTER_R + 6), WHEEL_CY + math.sin(ang) * (WHEEL_OUTER_R + 6))
        p1 = (WHEEL_CX + math.cos(ang) * (WHEEL_OUTER_R + 16), WHEEL_CY + math.sin(ang) * (WHEEL_OUTER_R + 16))
        draw.line([p0, p1], fill=C_GOLD_HI, width=2)

    # Category Header Tabs (< ATTACK | BUFF / DEBUFF >)
    draw_centered_text(draw, WHEEL_CX, TAB_ATTACK_RECT[1] - 18, "D-PAD L / R", f_hub_sm, C_TEXT_DIM)
    lx, cy_t = TAB_ATTACK_RECT[0] - 24, TAB_ATTACK_RECT[1] + TAB_ATTACK_RECT[3] / 2
    draw.polygon([(lx - 8, cy_t), (lx + 5, cy_t - 9), (lx + 5, cy_t + 9)], fill=C_CYAN_HI)
    rx = TAB_BUFF_DEBUFF_RECT[0] + TAB_BUFF_DEBUFF_RECT[2] + 24
    draw.polygon([(rx + 8, cy_t), (rx - 5, cy_t - 9), (rx - 5, cy_t + 9)], fill=C_CYAN_HI)

    for key, rect, label, cnt in [
        ("ATTACK", TAB_ATTACK_RECT, "ATTACK", len(ATTACK_SPELLS)),
        ("BUFF_DEBUFF", TAB_BUFF_DEBUFF_RECT, "BUFF / DEBUFF", len(BUFF_DEBUFF_SPELLS)),
    ]:
        active = page == key
        draw_chamfer_box(
            draw,
            rect,
            6,
            (14, 58, 64, 240) if active else (5, 16, 20, 215),
            C_GOLD_HI if active else C_TEAL_BORDER,
            2 if active else 1,
        )
        if active:
            draw.rectangle([rect[0] + 10, rect[1] + rect[3] - 4, rect[0] + rect[2] - 10, rect[1] + rect[3] - 1], fill=C_GOLD_HI)
        draw_centered_text(draw, rect[0] + rect[2] / 2, rect[1] + 9, f"{label} ({cnt})", f_tab, C_TEXT_HI if active else C_TEXT_DIM)

    # Polar wedges
    spells = ATTACK_SPELLS if page == "ATTACK" else BUFF_DEBUFF_SPELLS
    inv_prepared = {sid: sname for sname, sid in prepared.items()}
    count = len(spells)
    span = math.tau / count
    gap = 0.028 if count <= 8 else 0.020

    for idx, sp in enumerate(spells):
        mid_ang = -math.pi / 2 + idx * span
        a0 = mid_ang - span * 0.5 + gap
        a1 = mid_ang + span * 0.5 - gap
        is_hl = highlighted_idx == idx
        bound_slot = inv_prepared.get(sp["id"])
        is_flashing = assign_flash_slot is not None and bound_slot == assign_flash_slot
        align_col = ALIGN_COLORS[sp["align"]]

        r_out = WHEEL_OUTER_R + (8 if is_hl else 0)
        if is_flashing:
            fill = (112, 92, 26, 246)
        elif is_hl:
            fill = (18, 88, 94, 246)
        elif bound_slot:
            fill = (10, 44, 50, 236)
        else:
            fill = (6, 20, 25, 226)
        draw_arc_sector_poly(draw, WHEEL_CX, WHEEL_CY, WHEEL_INNER_R, r_out, a0, a1, fill)

        if is_hl or is_flashing:
            draw_arc_sector_poly(draw, WHEEL_CX, WHEEL_CY, r_out - 5, r_out, a0, a1, C_WHITE_GOLD if is_flashing else C_GOLD_HI)
            draw_arc_sector_poly(draw, WHEEL_CX, WHEEL_CY, WHEEL_INNER_R, WHEEL_INNER_R + 3, a0, a1, C_CYAN_HI)
        elif bound_slot:
            draw_arc_sector_poly(draw, WHEEL_CX, WHEEL_CY, r_out - 3, r_out, a0, a1, (*align_col[:3], 210))
        else:
            draw_arc_sector_poly(draw, WHEEL_CX, WHEEL_CY, r_out - 1.5, r_out, a0, a1, (41, 148, 158, 115))

        mid_r = (WHEEL_INNER_R + r_out) * 0.50
        wx = WHEEL_CX + math.cos(mid_ang) * mid_r
        wy = WHEEL_CY + math.sin(mid_ang) * mid_r

        # Icon well
        ic_dim = 36
        well = (wx - ic_dim / 2, wy - 12 - ic_dim / 2, ic_dim, ic_dim)
        draw_chamfer_box(draw, well, 3, (4, 12, 16, 240), C_GOLD_HI if is_hl else (*align_col[:3], 190), 2 if is_hl else 1)
        paste_icon(img, draw, icons, sp["icon"], (int(well[0] + 2), int(well[1] + 2), ic_dim - 4, ic_dim - 4), align_col)

        # Short spell name
        ny = well[1] + ic_dim + 4
        draw_centered_text(draw, wx, ny, sp["short"], f_wedge, C_TEXT_HI if is_hl else C_TEXT_MID)

        # Tier diamonds
        pips = min(3, sp["tier"])
        py = ny + 17
        px0 = wx - (pips - 1) * 4.5
        for p in range(pips):
            px = px0 + p * 9
            pc = C_GOLD_HI if is_hl else align_col
            draw.polygon([(px, py - 2.5), (px + 2.5, py), (px, py + 2.5), (px - 2.5, py)], fill=pc)

        # Bound button badge cleanly inside outer rim
        if bound_slot:
            b_lbl, b_col = SLOT_META[bound_slot]
            br = r_out - 21
            bx = WHEEL_CX + math.cos(mid_ang) * br
            by = WHEEL_CY + math.sin(mid_ang) * br
            bw, bh = 32, 17
            draw_chamfer_box(
                draw,
                (bx - bw / 2, by - bh / 2, bw, bh),
                3,
                (4, 14, 18, 245),
                C_WHITE_GOLD if is_flashing else b_col,
                2 if (is_flashing or is_hl) else 1,
            )
            draw_centered_text(draw, bx, by - 6, b_lbl, f_badge, C_WHITE_GOLD if is_flashing else b_col)

    # Center terminal hub
    hub_r = WHEEL_INNER_R - 5
    draw.ellipse([WHEEL_CX - hub_r, WHEEL_CY - hub_r, WHEEL_CX + hub_r, WHEEL_CY + hub_r], fill=(4, 14, 18, 246))
    draw_ring_circle(draw, WHEEL_CX, WHEEL_CY, hub_r, C_GOLD_HI if highlighted_idx is not None else C_TEAL_BORDER, 2)
    draw_ring_circle(draw, WHEEL_CX, WHEEL_CY, hub_r - 5, (46, 184, 184, 96), 1)

    if aim_dir is not None:
        ax, ay = aim_dir
        draw.line(
            [(WHEEL_CX + ax * (WHEEL_INNER_R - 9), WHEEL_CY + ay * (WHEEL_INNER_R - 9)),
             (WHEEL_CX + ax * (WHEEL_INNER_R + 10), WHEEL_CY + ay * (WHEEL_INNER_R + 10))],
            fill=C_GOLD_HI,
            width=4,
        )

    if highlighted_idx is not None:
        sp = spells[highlighted_idx]
        hdr = "BOUND TO [X]!" if assign_flash_slot else "ASSIGN MODE // 0.20X"
        draw_centered_text(draw, WHEEL_CX, WHEEL_CY - 54, hdr, f_hub_sm, C_WHITE_GOLD if assign_flash_slot else C_GOLD_HI)
        draw_centered_text(draw, WHEEL_CX, WHEEL_CY - 35, sp["name"], f_hub_title, C_TEXT_HI)
        draw_centered_text(draw, WHEEL_CX, WHEEL_CY - 11, f"{sp['fp']} FP  |  T{sp['tier']}  |  {sp['align']}", f_hub_sub, C_CYAN_HI)
        # Split tagline cleanly into 2 short lines
        words = sp["tag"].split()
        l1, l2 = "", ""
        for w in words:
            if not l2 and (not l1 or len(l1) + 1 + len(w) <= 20):
                l1 = f"{l1} {w}".strip()
            else:
                l2 = f"{l2} {w}".strip()
        draw_centered_text(draw, WHEEL_CX, WHEEL_CY + 10, l1, f_hub_sm, C_TEXT_MID)
        if l2:
            draw_centered_text(draw, WHEEL_CX, WHEEL_CY + 24, l2, f_hub_sm, C_TEXT_MID)
        draw_centered_text(draw, WHEEL_CX, WHEEL_CY + 44, "PRESS X A B LT RT Y", f_hub_sm, C_GOLD_HI)
    else:
        draw_centered_text(draw, WHEEL_CX, WHEEL_CY - 50, "QUICK-CAST // 0.20X", f_hub_sm, C_CYAN_HI)
        draw_centered_text(draw, WHEEL_CX, WHEEL_CY - 30, "FORCE WHEEL", f_hub_title, C_TEXT_HI)
        # Mini FP bar
        bar = (WHEEL_CX - 54, WHEEL_CY - 3, 108, 8)
        draw.rectangle([bar[0], bar[1], bar[0] + bar[2], bar[1] + bar[3]], fill=(10, 26, 46, 230), outline=C_TEAL_BORDER)
        draw.rectangle([bar[0] + 1, bar[1] + 1, bar[0] + bar[2] * 0.78, bar[1] + bar[3] - 1], fill=(56, 198, 245, 255))
        draw_centered_text(draw, WHEEL_CX, WHEEL_CY + 10, "FP 140 / 180", f_hub_sub, C_TEXT_MID)
        draw_centered_text(draw, WHEEL_CX, WHEEL_CY + 29, "TAP X A B LT RT Y: CAST", f_hub_sm, C_GOLD_HI)
        draw_centered_text(draw, WHEEL_CX, WHEEL_CY + 44, "R-STICK / D-PAD: BIND", f_hub_sm, C_TEXT_DIM)

    # Bottom 6-Button Prepared Strip
    slot_w, gap_s = 102.0, 7.0
    total_w = 6 * slot_w + 5 * gap_s
    x0 = WHEEL_CX - total_w * 0.5
    for idx, sname in enumerate(SLOT_ORDER):
        rx0 = x0 + idx * (slot_w + gap_s)
        rect = (rx0, 618.0, slot_w, 44.0)
        b_lbl, b_col = SLOT_META[sname]
        flashing = assign_flash_slot == sname
        draw_chamfer_box(
            draw,
            rect,
            4,
            (74, 70, 14, 245) if flashing else (5, 16, 20, 236),
            C_WHITE_GOLD if flashing else C_TEAL_BORDER,
            2 if flashing else 1,
        )
        sid = prepared.get(sname)
        sp = SPELLS_BY_ID.get(sid) if sid else None
        ic_box = (int(rx0 + 6), 626, 28, 28)
        draw.rectangle([ic_box[0], ic_box[1], ic_box[0] + 28, ic_box[1] + 28], fill=(3, 9, 13, 245))
        if sp:
            paste_icon(img, draw, icons, sp["icon"], ic_box, ALIGN_COLORS[sp["align"]])
            draw.text((rx0 + 38, 623), b_lbl, font=f_strip, fill=C_WHITE_GOLD if flashing else b_col)
            draw.text((rx0 + 82, 624), str(sp["fp"]), font=f_hub_sm, fill=C_TEXT_DIM)
            draw.text((rx0 + 38, 641), sp["short"][:9], font=f_strip, fill=C_TEXT_HI)

    footer = (
        "PRESS X / A / B / LT / RT / Y TO ASSIGN  |  D-PAD L/R: SWAP MENU  |  R3: NEUTRAL  |  RELEASE RB: CLOSE"
        if highlighted_idx is not None
        else "D-PAD L/R: ATTACK / BUFF-DEBUFF  |  R-STICK: HIGHLIGHT TO ASSIGN  |  X A B LT RT Y: QUICK-CAST  |  RELEASE RB: CLOSE"
    )
    draw_centered_text(draw, WHEEL_CX, 672, footer, f_hint, C_TEXT_DIM)
    return img


def render_bottom_left_comparison_panel(icons: Dict[str, Image.Image], prepared: Dict[str, int]) -> Image.Image:
    """Panel 4: Side-by-side BEFORE (old 8-slot Force clutter) vs AFTER (MED|SABER|FORCE|MINE + Compact RB Dock)."""
    img = make_scene_backdrop()
    draw = ImageDraw.Draw(img, "RGBA")

    f_hdr = load_font(15, bold=True)
    f_sub = load_font(12, bold=True)
    f_sm = load_font(10, bold=True)
    f_xs = load_font(9, bold=True)

    draw_chamfer_box(draw, (14, 12, 760, 28), 5, (8, 28, 36, 230), C_TEAL_BORDER, 1)
    draw.text((26, 18), "4. BOTTOM-LEFT HUD REPLACEMENT: OLD 8-SLOT CLUTTER VS. NEW COMPACT [RB] DOCK", font=f_hdr, fill=C_GOLD_HI)

    # --- TOP HALF: OLD 8-SLOT BAR (scaled 1.8x centered cleanly) ---
    draw.text((40, 74), "BEFORE: BULKY 8-SLOT ACTION BAR (4 CLUTTERED FORCE SLOTS REMOVED)", font=f_sub, fill=C_CRIMSON)
    old_x, old_y = 40.0, 106.0
    slot_w, slot_h, gap = 78.0, 114.0, 7.0
    old_slots = [
        ("MED",   "MEDPAC",  "X6",   "ii_medeqpmnt_001", False),
        ("BUFF",  "M.SPD",   "25FP", "ip_masterspeed",   True),
        ("STUN",  "STASIS",  "25FP", "ip_hold",          True),
        ("OFF",   "LIGHTN",  "20FP", "ip_lightning",     True),
        ("DEBUF", "BREACH",  "30FP", "ip_breach",        True),
        ("SABER", "SORESU",  "III",  "ifrm_saber03",     False),
        ("FORCE", "POTENCY", "F2",   "ifrm_force02",     False),
        ("MINE",  "FRAG",    "X4",   "ii_trapkit_001",   False),
    ]
    tray_w = len(old_slots) * slot_w + (len(old_slots) - 1) * gap + 18
    draw_chamfer_box(draw, (old_x, old_y, tray_w, slot_h + 14), 7, (8, 22, 26, 230), C_TEAL_BORDER, 2)
    for i, (tag, lbl, sub, ic, removed) in enumerate(old_slots):
        sx = old_x + 9 + i * (slot_w + gap)
        sy = old_y + 7
        draw_chamfer_box(
            draw,
            (sx, sy, slot_w, slot_h),
            4,
            (38, 12, 14, 215) if removed else (6, 18, 22, 230),
            (220, 68, 68, 200) if removed else C_TEAL_BORDER,
            2 if removed else 1,
        )
        draw.text((sx + 6, sy + 5), str(i + 1), font=f_sm, fill=C_TEXT_DIM if removed else C_CYAN_HI)
        paste_icon(img, draw, icons, ic, (int(sx + 16), int(sy + 24), 46, 46), C_TEAL_BORDER)
        draw_centered_text(draw, sx + slot_w / 2, sy + 78, lbl, f_sm, C_TEXT_DIM if removed else C_TEXT_HI)
        draw_centered_text(draw, sx + slot_w / 2, sy + 94, sub, f_xs, C_TEXT_DIM)
        if removed:
            draw.line([(sx + 4, sy + 4), (sx + slot_w - 4, sy + slot_h - 4)], fill=(255, 65, 65, 220), width=3)
            draw.line([(sx + slot_w - 4, sy + 4), (sx + 4, sy + slot_h - 4)], fill=(255, 65, 65, 220), width=3)

    # Red callout bracket under removed slots 1..4
    rx0 = old_x + 9 + 1 * (slot_w + gap)
    rx1 = old_x + 9 + 5 * (slot_w + gap) - gap
    draw.rectangle([rx0, old_y + slot_h + 18, rx1, old_y + slot_h + 38], fill=(92, 18, 22, 230), outline=C_CRIMSON)
    draw_centered_text(draw, (rx0 + rx1) / 2, old_y + slot_h + 22, "REPLACED BY HOLD-RB FORCE WHEEL + 6-BUTTON DOCK", f_sm, C_TEXT_HI)

    # --- BOTTOM HALF: EXACT 1:1 `1280 x 720` NEW BOTTOM HUD STRIP ---
    draw.text((40, 320), "AFTER (EXACT 1:1 1280x720 BOTTOM HUD GEOMETRY -- ZERO POSTURE BAR OVERLAP!):", font=f_sub, fill=C_CYAN_HI)

    # Zoomed 1.55x preview box of new bottom-left bar + compact dock + posture bar (`x = 10..761`)
    s = 1.55
    ox, oy = 40.0, 365.0
    def sxp(x: float) -> float: return ox + (x - 10.0) * s
    def syp(y: float) -> float: return oy + (y - 610.0) * s

    # Preserved 4 non-Force utility slots (`x = 10..261.5, y = 622..712`)
    keep = [
        ("MED",   "MEDPAC",  "X6",  "ii_medeqpmnt_001"),
        ("SABER", "SORESU",  "III", "ifrm_saber03"),
        ("FORCE", "POTENCY", "F2",  "ifrm_force02"),
        ("MINE",  "FRAG",    "X4",  "ii_trapkit_001"),
    ]
    draw_chamfer_box(draw, (sxp(10), syp(622), 251.5 * s, 90 * s), 8, (8, 22, 26, 235), C_TEAL_BORDER, 2)
    for i, (tag, lbl, sub, ic) in enumerate(keep):
        kx = 17.0 + i * (56.0 + 4.5)
        draw_chamfer_box(draw, (sxp(kx), syp(624), 56 * s, 86 * s), 5, (6, 18, 22, 235), C_TEAL_BORDER, 1)
        draw.text((sxp(kx + 4), syp(627)), tag, font=f_xs, fill=C_GOLD_HI)
        paste_icon(img, draw, icons, ic, (int(sxp(kx + 9)), int(syp(640)), int(38 * s), int(38 * s)), C_TEAL_BORDER)
        draw_centered_text(draw, sxp(kx + 28), syp(682), lbl, f_sm, C_TEXT_HI)
        draw_centered_text(draw, sxp(kx + 28), syp(696), sub, f_xs, C_TEXT_MID)

    # New Compact [RB] 6-Button Prepared Dock (`x = 266..512, y = 618..712`)
    dx, dy = COMPACT_DOCK_ORIGIN
    draw_chamfer_box(draw, (sxp(dx), syp(dy), COMPACT_DOCK_W * s, COMPACT_DOCK_H * s), 8, (6, 18, 24, 242), C_CYAN_HI, 2)
    draw_chamfer_box(draw, (sxp(dx + 6.5), syp(dy + 3.5), 98 * s, 14.5 * s), 4, (14, 58, 66, 245), C_GOLD_HI, 1)
    draw.text((sxp(dx + 12), syp(dy + 5.5)), "[RB] FORCE WHEEL", font=f_sm, fill=C_GOLD_HI)
    draw.text((sxp(dx + 152), syp(dy + 5.5)), "FP 140/180 | ATK", font=f_sm, fill=C_TEXT_MID)

    for gidx, sname in enumerate(DOCK_GRID_ORDER):
        col = gidx % 3
        row = gidx // 3
        tx = dx + 6.5 + col * (75.0 + 4.0)
        ty = dy + 21.0 + row * (33.0 + 4.0)
        b_lbl, b_col = SLOT_META[sname]
        draw_chamfer_box(draw, (sxp(tx), syp(ty), 75 * s, 33 * s), 4, (4, 13, 18, 242), (36, 128, 138, 190), 1)
        sid = prepared.get(sname)
        sp = SPELLS_BY_ID.get(sid) if sid else None
        if sp:
            paste_icon(img, draw, icons, sp["icon"], (int(sxp(tx + 3.5)), int(syp(ty + 5.5)), int(22 * s), int(22 * s)), ALIGN_COLORS[sp["align"]])
            draw.text((sxp(tx + 28), syp(ty + 4)), sname, font=f_sm, fill=b_col)
            draw.text((sxp(tx + 57), syp(ty + 4)), str(sp["fp"]), font=f_xs, fill=C_TEXT_DIM)
            draw.text((sxp(tx + 28), syp(ty + 17.5)), sp["dock"], font=f_sm, fill=C_TEXT_HI)

    # Bottom-center Posture bar (`x = 519..761, y = 680..708`) showing exact 7 px clearance!
    draw_chamfer_box(draw, (sxp(519), syp(680), 242 * s, 28 * s), 6, (6, 18, 22, 235), C_TEAL_BORDER, 2)
    draw.text((sxp(529), syp(683)), "FORM III: SORESU  |  POTENCY", font=f_sm, fill=C_CYAN_HI)
    draw.rectangle([sxp(529), syp(697), sxp(750), syp(703)], fill=(12, 24, 28, 235), outline=C_TEAL_BORDER)
    draw.rectangle([sxp(530), syp(698), sxp(700), syp(702)], fill=C_GOLD_HI)

    # Dimension callout arrows below the zoomed bar
    y_dim = syp(718)
    draw_centered_text(draw, sxp(136), y_dim, "PRESERVED UTILITY (X=10..261.5)", f_sm, C_EMERALD)
    draw_centered_text(draw, sxp(389), y_dim, "NEW COMPACT [RB] DOCK (X=266..512)", f_sm, C_GOLD_HI)
    draw_centered_text(draw, sxp(640), y_dim, "POSTURE BAR (X=519..761)", f_sm, C_TEXT_MID)

    # Compact control summary strip at bottom
    draw_chamfer_box(draw, (40, 614, 1200, 80), 6, (6, 20, 26, 235), C_TEAL_BORDER, 1)
    draw.text((60, 626), "ZERO-ACCIDENT ERGONOMICS (X, A, B, LT, RT, Y):", font=f_sub, fill=C_GOLD_HI)
    draw.text((60, 648), "- HOLD RB (NEUTRAL R-STICK) + TAP X/A/B/LT/RT/Y  ->  INSTANT QUICK-CAST (LEFT STICK KEEPS RUNNING, WORKS FROM SPEEDER SADDLE!)", font=f_sm, fill=C_TEXT_HI)
    draw.text((60, 668), "- HOLD RB + R-STICK / D-PAD L/R (SWAP ATTACK <-> BUFF/DEBUFF) + PRESS X/A/B/LT/RT/Y  ->  LIVE ASSIGN WITH SWAP DEDUPLICATION!", font=f_sm, fill=C_CYAN_HI)
    return img


def main() -> int:
    parser = argparse.ArgumentParser(description="Render 4-panel Radial Force Wheel QA contact sheet PNG.")
    parser.add_argument("--out", required=True, help="Output PNG path")
    args = parser.parse_args()

    icons = load_retail_icons()
    print(f"Loaded {len(icons)} authentic retail KOTOR II GUI icons from swpc_tex_gui.erf")

    prepared_initial = {"X": 26, "A": 29, "B": 37, "LT": 28, "RT": 9, "Y": 35}
    prepared_swapped = {"X": 35, "A": 29, "B": 37, "LT": 28, "RT": 9, "Y": 26}

    p1 = render_wheel_panel(
        icons,
        page="ATTACK",
        highlighted_idx=None,
        prepared=prepared_initial,
        banner_title="1. HOLD [RB] -> ATTACK PAGE (NEUTRAL STICK = INSTANT QUICK-CAST)",
    )
    p2 = render_wheel_panel(
        icons,
        page="BUFF_DEBUFF",
        highlighted_idx=0,
        prepared=prepared_initial,
        aim_dir=(0.0, -1.0),
        banner_title="2. [D-PAD RIGHT] -> BUFF / DEBUFF PAGE (HIGHLIGHTED MASTER SPEED)",
    )
    # Right stick tilted to 2 o'clock (Lightning, wedge 1 of 6 -> angle = -pi/2 + pi/3 = -pi/6)
    ang_light = -math.pi / 2 + math.tau / 6
    p3 = render_wheel_panel(
        icons,
        page="ATTACK",
        highlighted_idx=1,
        prepared=prepared_swapped,
        assign_flash_slot="X",
        aim_dir=(math.cos(ang_light), math.sin(ang_light)),
        banner_title="3. LIVE ASSIGN CONFIRMATION: [RB + X] ON FORCE LIGHTNING",
    )
    p4 = render_bottom_left_comparison_panel(icons, prepared_initial)

    # Assemble crisp 2x2 1920x1080 contact sheet (each panel 960x540 = exact 16:9!)
    pw, ph = 960, 540
    sheet = Image.new("RGBA", (pw * 2, ph * 2), (4, 12, 16, 255))
    for img_p, pos in [(p1, (0, 0)), (p2, (pw, 0)), (p3, (0, ph)), (p4, (pw, ph))]:
        sheet.alpha_composite(img_p.resize((pw, ph), Image.Resampling.LANCZOS), pos)
    sdraw = ImageDraw.Draw(sheet, "RGBA")
    sdraw.line([(pw, 0), (pw, ph * 2)], fill=C_TEAL_BORDER, width=2)
    sdraw.line([(0, ph), (pw * 2, ph)], fill=C_TEAL_BORDER, width=2)

    out_path = Path(args.out)
    out_path.parent.mkdir(parents=True, exist_ok=True)
    sheet.convert("RGB").save(out_path, format="PNG")
    print(f"Saved 4-panel Force Wheel QA contact sheet -> {out_path} ({sheet.size[0]}x{sheet.size[1]})")
    return 0


if __name__ == "__main__":
    sys.exit(main())
