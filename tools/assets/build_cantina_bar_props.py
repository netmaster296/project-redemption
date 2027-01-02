"""
Project Redemption — High-Craft 3951 BBY Telos Cantina Barware, Bar Hardware & Pazaak Deck
(`tools/assets/build_cantina_bar_props.py`, Blender 4.5, `odyssey_z_up = true`)

Clean-room museum-grade 3D PBR upgrades for `207tel` (Telos Citadel Cantina) & game-wide Pazaak tables:
  1. `pack/models/pr_tel_cantina_barware.glb` (`[[room_replacements]]`, `207tel_1`, hides `Object21..23, 27, 28`):
     All 91 barback overhead shelf bottles (upgraded from 5.5 cm flat 2D cutouts to full-round 3D bottles
     fitting cleanly inside the 43–48 cm `Object07` shelf cavity), under-counter glassware, and main bar
     countertop bottles/tumblers/shot glasses at exact vanilla coordinates.
  2. `pack/models/pr_tel_cantina_tableware.glb` (`[[room_replacements]]`, `207tel_1`, hides `Object24..26, 29..33`):
     All 31 tabletop bottles, fluted highballs, cantina tankards, and shot glasses across all 7 Cantina &
     Pazaak seating tables.
  3. `pack/models/pr_tel_cantina_bar_hw.glb` (`[[room_replacements]]`, `207tel_1`, hides `GR_Bar1..3, GR_Duct,
     Object13..15, Box02, Object34`):
     - Left-end IG-88-inspired pressurized Cantina Beverage Dispenser Tower + twin backlit amber/teal
       fluid sight canisters + curved brass spigot & pull lever.
     - Left-end 4-spigot brass & durasteel Draft Tap Console + perforated stainless steel drip grate tray.
     - Bartender's countertop Point-of-Sale Order Terminal with angled bloom-safe Aurebesh drink menu.
  4. `pack/models/pr_env_pazaak_deck.glb` (mounted on `plc_pazaak` via `pack/redeemed_anim.toml` `[models]`):
     Exact `0.788 x 0.542 x 0.040 m` grounded at `Z=0.0` — brushed-brass/walnut draw-deck cradle holding a
     striated 4 cm card stack, 11 beveled 3D KOTOR II Pazaak cards (crisp `+2`, `-3`, `±1`, `4`, `7`, `9` &
     ornate bronze Republic card backs), plus miniature stacks of octagonal Republic credit chits.

All materials strictly bloom-safe (`max RGB <= 195/255`) to harmonize with `@lore-lighting`'s muted smoky
`207tel` Cantina & `@assessment-gate`'s 4x Cantina architecture textures. Zero red backfaces, 0.0% inverted UVs.

Usage:
  blender --background -t 4 --python tools/assets/build_cantina_bar_props.py
"""
from __future__ import annotations

import math
import random
import sys
import tempfile
from pathlib import Path

import bmesh
import bpy
import numpy as np
from mathutils import Euler, Matrix, Vector

SCRIPT_DIR = Path(__file__).resolve().parent
REPO_ROOT = SCRIPT_DIR.parent.parent
if str(SCRIPT_DIR) not in sys.path:
    sys.path.insert(0, str(SCRIPT_DIR))

from build_env_pbr_lib import (
    _merge_sub,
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
)

# ==============================================================================
# 0. EXACT VANILLA ROOM-SPACE COORDINATES (`207tel_1.mdl` & `plc_pazaak.mdl`)
# ==============================================================================

BARWARE_OFFSET = (2.80, 13.80, 10.25)
TABLEWARE_OFFSET = (4.00, 18.50, 10.78)
BAR_HW_OFFSET = (0.50, 12.20, 10.53)

# 91 bar/shelf/countertop bottles & glasses (cx, cy, z0, kind, vanilla_node)
# Overhead shelf Y clamped cleanly inside Object07 recess (front=13.772/13.825, back=14.252)
BAR_ITEMS: list[tuple[float, float, float, str, str]] = [
    (+2.8498, +13.9060, +12.2850, "med", "Object21"),
    (+3.0214, +14.0305, +12.2850, "med", "Object21"),
    (+3.3736, +14.1258, +12.2850, "med", "Object21"),
    (+4.1895, +13.9060, +12.2850, "med", "Object21"),
    (+4.9127, +14.0305, +12.2850, "med", "Object21"),
    (+5.2649, +14.1258, +12.2850, "med", "Object21"),
    (+2.4963, +13.8650, +12.2850, "squat", "Object21"),
    (+3.1887, +13.8650, +12.2850, "tall", "Object21"),
    (+3.5983, +13.8650, +12.2850, "squat", "Object21"),
    (+3.6257, +14.0732, +12.2850, "tall", "Object21"),
    (+3.8794, +13.8650, +12.2850, "tall", "Object21"),
    (+4.0460, +13.8650, +12.2850, "squat", "Object21"),
    (+4.4112, +13.8650, +12.2850, "tall", "Object21"),
    (+4.7367, +13.8650, +12.2850, "squat", "Object21"),
    (+5.0800, +13.8650, +12.2850, "tall", "Object21"),
    (+5.4896, +13.8650, +12.2850, "squat", "Object21"),
    (+5.6644, +13.8650, +12.2850, "squat", "Object21"),
    (+6.0296, +13.8650, +12.2850, "tall", "Object21"),
    (+2.3266, +14.3121, +10.5500, "mug", "Object22"),
    (+2.5192, +14.3432, +10.5500, "mug", "Object22"),
    (+2.6679, +14.3138, +10.5500, "mug", "Object22"),
    (+2.7676, +14.3736, +10.5500, "mug", "Object22"),
    (+3.1544, +14.3121, +10.5500, "mug", "Object22"),
    (+3.2607, +14.3593, +10.5500, "mug", "Object22"),
    (+3.3727, +14.3121, +10.5510, "shot", "Object22"),
    (+3.4662, +14.3593, +10.5510, "shot", "Object22"),
    (+3.5787, +14.3151, +10.5500, "mug", "Object22"),
    (+3.6875, +14.3563, +10.5500, "mug", "Object22"),
    (+3.8064, +14.3121, +10.5500, "mug", "Object22"),
    (+4.0028, +14.3593, +10.5500, "mug", "Object22"),
    (+4.1307, +14.3121, +10.5500, "mug", "Object22"),
    (+4.2370, +14.3593, +10.5500, "mug", "Object22"),
    (+4.4320, +14.3121, +10.5500, "mug", "Object22"),
    (+4.5383, +14.3593, +10.5500, "mug", "Object22"),
    (+4.6959, +14.3121, +10.5500, "mug", "Object22"),
    (+4.9242, +14.3080, +10.5500, "mug", "Object22"),
    (+5.0266, +14.3633, +10.5500, "mug", "Object22"),
    (+2.7959, +14.2490, +10.2521, "highball", "Object23"),
    (+2.9639, +14.3108, +10.2521, "highball", "Object23"),
    (+3.0209, +14.2490, +10.2521, "highball", "Object23"),
    (+3.1404, +14.3108, +10.2521, "highball", "Object23"),
    (+3.2012, +14.2490, +10.2521, "highball", "Object23"),
    (+3.3206, +14.3785, +10.2521, "highball", "Object23"),
    (+2.3144, +14.2490, +10.2580, "shot", "Object23"),
    (+2.4347, +14.2490, +10.2580, "shot", "Object23"),
    (+2.5230, +14.3108, +10.2580, "shot", "Object23"),
    (+2.5824, +14.2490, +10.2580, "shot", "Object23"),
    (+2.6432, +14.3108, +10.2580, "shot", "Object23"),
    (+2.7082, +14.3108, +10.2580, "shot", "Object23"),
    (+3.4735, +14.2490, +10.2578, "mug", "Object23"),
    (+3.5929, +14.3785, +10.2578, "mug", "Object23"),
    (+3.8271, +14.3785, +10.2578, "mug", "Object23"),
    (+3.9178, +14.2490, +10.2581, "shot", "Object23"),
    (+3.9904, +14.3710, +10.2581, "shot", "Object23"),
    (+4.0381, +14.3055, +10.2581, "shot", "Object23"),
    (+4.1106, +14.3710, +10.2581, "shot", "Object23"),
    (+4.2583, +14.3710, +10.2581, "shot", "Object23"),
    (+4.3961, +14.2490, +10.2614, "mug", "Object23"),
    (+4.5156, +14.3785, +10.2614, "mug", "Object23"),
    (+4.7420, +14.3785, +10.2614, "mug", "Object23"),
    (+4.8568, +14.2490, +10.2614, "mug", "Object23"),
    (+4.9762, +14.3785, +10.2614, "mug", "Object23"),
    (+0.2573, +14.0548, +10.9837, "mug", "Object27"),
    (+4.3961, +14.3522, +10.9837, "mug", "Object27"),
    (-0.6279, +12.5155, +10.9865, "mug", "Object27"),
    (-0.5521, +12.9602, +10.9912, "highball", "Object27"),
    (-0.5105, +13.2339, +10.9949, "shot", "Object27"),
    (+0.0775, +13.8265, +10.9930, "tall", "Object27"),
    (+1.4194, +14.3522, +10.9949, "shot", "Object27"),
    (+1.6522, +14.3374, +10.9912, "highball", "Object27"),
    (+3.3727, +14.3522, +10.9882, "shot", "Object27"),
    (+3.9513, +14.3956, +10.9923, "squat", "Object27"),
    (+2.0155, +14.5086, +10.9978, "mug", "Object27"),
    (+2.8575, +13.9436, +12.9330, "med", "Object28"),
    (+4.2468, +14.0681, +12.9330, "med", "Object28"),
    (+4.6013, +14.1633, +12.9330, "med", "Object28"),
    (+5.1240, +13.9436, +12.9330, "med", "Object28"),
    (+5.2955, +14.0681, +12.9330, "med", "Object28"),
    (+5.6477, +14.1633, +12.9330, "med", "Object28"),
    (+2.5475, +13.9050, +12.9330, "tall", "Object28"),
    (+2.7141, +13.9050, +12.9330, "squat", "Object28"),
    (+3.0793, +13.9050, +12.9330, "tall", "Object28"),
    (+3.3031, +13.9050, +12.9330, "squat", "Object28"),
    (+3.4779, +13.9050, +12.9330, "squat", "Object28"),
    (+3.8431, +13.9050, +12.9330, "tall", "Object28"),
    (+4.0708, +13.9050, +12.9330, "squat", "Object28"),
    (+4.4141, +13.9050, +12.9330, "tall", "Object28"),
    (+4.7704, +13.9050, +12.9330, "squat", "Object28"),
    (+5.4628, +13.9050, +12.9330, "tall", "Object28"),
    (+5.8724, +13.9050, +12.9330, "squat", "Object28"),
    (+5.8998, +14.1107, +12.9330, "tall", "Object28"),
]

# 31 cantina & Pazaak seating table bottles & glasses
TABLE_ITEMS: list[tuple[float, float, float, str, str]] = [
    (-3.9110, +25.2249, +10.9082, "squat", "Object24"),
    (-4.5016, +24.0496, +10.9186, "mug", "Object24"),
    (-4.4258, +24.4942, +10.9232, "highball", "Object24"),
    (-3.6164, +25.5888, +10.9157, "mug", "Object24"),
    (+1.8813, +24.1318, +10.9147, "tall", "Object25"),
    (+0.6492, +25.1321, +10.9213, "shot", "Object25"),
    (+0.8820, +25.1173, +10.9176, "highball", "Object25"),
    (+1.5847, +25.7122, +10.9242, "mug", "Object25"),
    (-9.4903, +18.2078, +10.7836, "shot", "Object26"),
    (-9.2575, +18.0786, +10.7798, "highball", "Object26"),
    (-9.2575, +18.8317, +10.7798, "highball", "Object26"),
    (-9.2437, +18.6227, +10.7834, "med", "Object26"),
    (-9.0961, +18.0125, +10.7863, "med", "Object26"),
    (-8.8942, +18.2498, +10.7865, "mug", "Object26"),
    (-9.2525, +24.8490, +10.7819, "highball", "Object29"),
    (+13.5935, +21.4811, +10.7996, "squat", "Object30"),
    (+12.6163, +20.6006, +10.8099, "mug", "Object30"),
    (+12.8484, +20.9873, +10.8146, "highball", "Object30"),
    (+14.0002, +21.7131, +10.8071, "mug", "Object30"),
    (+16.7469, +21.0959, +10.8083, "tall", "Object31"),
    (+17.7632, +20.5533, +10.8149, "shot", "Object31"),
    (+17.8273, +20.7777, +10.8112, "highball", "Object31"),
    (+15.5831, +21.4871, +10.8178, "mug", "Object31"),
    (+12.3024, +12.7145, +10.8141, "highball", "Object32"),
    (+13.2121, +12.3962, +10.8112, "tall", "Object32"),
    (+12.3665, +12.9389, +10.8178, "shot", "Object32"),
    (+14.3759, +12.0051, +10.8207, "mug", "Object32"),
    (+17.3379, +12.8199, +10.8096, "squat", "Object33"),
    (+16.3608, +11.9394, +10.8200, "mug", "Object33"),
    (+16.5929, +12.3262, +10.8247, "highball", "Object33"),
    (+17.7447, +13.0519, +10.8171, "mug", "Object33"),
]

# Exact 11 individual cards + draw deck from `plc_pazaak.mdl` (`0.788 x 0.542 x 0.040 m`)
# (cx, cy, z0, yaw_deg, tile_name)
PAZAAK_CARDS: list[tuple[float, float, float, float, str]] = [
    (-0.1535, +0.0691, 0.0005, +0.0, "main_4"),
    (-0.3371, -0.1068, 0.0005, +2.5, "back"),
    (-0.3535, -0.0135, 0.0005, +0.0, "back"),
    (-0.3344, +0.0751, 0.0005, -6.5, "back"),
    (-0.3408, +0.1723, 0.0005, +0.0, "back"),
    (-0.1567, +0.2322, 0.0005, +0.0, "main_7"),
    (-0.0854, +0.1863, 0.0032, +3.5, "plus_2"),
    (+0.1481, +0.2130, 0.0005, +180.0, "main_9"),
    (+0.3117, +0.1763, 0.0005, -175.5, "back"),
    (+0.3088, -0.0057, 0.0005, +178.0, "back"),
    (+0.0382, -0.1353, 0.0005, +175.0, "flip_1"),
]


# ==============================================================================
# 1. CLEAN-ROOM PROCEDURAL PBR TEXTURES & MATERIALS (ALL BLOOM-SAFE <= 195/255)
# ==============================================================================

def _draw_segment(canvas: np.ndarray, x0: float, y0: float, x1: float, y1: float, half_w: float, val: float = 1.0) -> None:
    """Anti-aliased capsule stroke in normalized [0..1] tile coords (y=0 top, y=1 bottom)."""
    h, w = canvas.shape
    pad = half_w + 2.0 / max(h, w)
    ix0 = max(0, int((min(x0, x1) - pad) * w))
    ix1 = min(w, int((max(x0, x1) + pad) * w) + 1)
    iy0 = max(0, int((min(y0, y1) - pad) * h))
    iy1 = min(h, int((max(y0, y1) + pad) * h) + 1)
    if ix0 >= ix1 or iy0 >= iy1:
        return
    yy, xx = np.mgrid[iy0:iy1, ix0:ix1].astype(np.float32)
    xx = (xx + 0.5) / w
    yy = (yy + 0.5) / h
    vx, vy = x1 - x0, y1 - y0
    l2 = vx * vx + vy * vy + 1e-8
    t = np.clip(((xx - x0) * vx + (yy - y0) * vy) / l2, 0.0, 1.0)
    px = x0 + t * vx
    py = y0 + t * vy
    dist = np.sqrt((xx - px) ** 2 + (yy - py) ** 2)
    aa = 1.4 / max(h, w)
    alpha = np.clip((half_w - dist) / aa + 0.5, 0.0, 1.0)
    canvas[iy0:iy1, ix0:ix1] = np.maximum(canvas[iy0:iy1, ix0:ix1], alpha * val)


# Clean bold sci-fi chamfered strokes for Pazaak numerals/symbols in unit box [0..1]x[0..1] (y=0 top)
_GLYPHS: dict[str, list[tuple[float, float, float, float]]] = {
    "1": [(0.36, 0.22, 0.54, 0.12), (0.54, 0.12, 0.54, 0.86), (0.32, 0.86, 0.74, 0.86)],
    "2": [(0.24, 0.26, 0.36, 0.14), (0.36, 0.14, 0.68, 0.14), (0.68, 0.14, 0.78, 0.28),
          (0.78, 0.28, 0.78, 0.42), (0.78, 0.42, 0.24, 0.86), (0.24, 0.86, 0.80, 0.86)],
    "3": [(0.24, 0.16, 0.72, 0.16), (0.72, 0.16, 0.78, 0.32), (0.78, 0.32, 0.66, 0.48),
          (0.40, 0.48, 0.68, 0.48), (0.68, 0.48, 0.78, 0.64), (0.78, 0.64, 0.72, 0.84),
          (0.72, 0.84, 0.24, 0.84)],
    "4": [(0.66, 0.86, 0.66, 0.14), (0.66, 0.14, 0.20, 0.60), (0.20, 0.60, 0.82, 0.60)],
    "7": [(0.22, 0.16, 0.78, 0.16), (0.78, 0.16, 0.42, 0.86)],
    "9": [(0.76, 0.48, 0.30, 0.48), (0.30, 0.48, 0.22, 0.34), (0.22, 0.34, 0.30, 0.16),
          (0.30, 0.16, 0.70, 0.16), (0.70, 0.16, 0.78, 0.30), (0.78, 0.30, 0.78, 0.72),
          (0.78, 0.72, 0.64, 0.86), (0.64, 0.86, 0.28, 0.86)],
    "+": [(0.50, 0.28, 0.50, 0.72), (0.24, 0.50, 0.76, 0.50)],
    "-": [(0.24, 0.50, 0.76, 0.50)],
    "±": [(0.50, 0.20, 0.50, 0.58), (0.26, 0.39, 0.74, 0.39), (0.26, 0.76, 0.74, 0.76)],
}


def _draw_glyph_string(canvas: np.ndarray, text: str, x0: float, y0: float, x1: float, y1: float, stroke: float = 0.022) -> None:
    n = len(text)
    if n == 0:
        return
    cw = (x1 - x0) / n
    ch = y1 - y0
    for i, ch_sym in enumerate(text):
        segs = _GLYPHS.get(ch_sym, [])
        gx0 = x0 + i * cw + cw * 0.06
        gw = cw * 0.88
        for sx0, sy0, sx1, sy1 in segs:
            _draw_segment(canvas, gx0 + sx0 * gw, y0 + sy0 * ch, gx0 + sx1 * gw, y0 + sy1 * ch, stroke)


class CantinaMaterialCache:
    """Clean-room Star Wars 3951 BBY cantina glassware, metalwork, POS display & Pazaak card PBR materials."""

    def __init__(self, tmp_dir: Path):
        self.tmp_dir = tmp_dir
        self._specs: dict[str, dict] = {}
        self._mats: dict[str, bpy.types.Material] = {}
        self._build_specs()

    def reset_for_scene(self) -> None:
        self._mats.clear()

    def get(self, key: str) -> bpy.types.Material:
        if key not in self._mats:
            self._mats[key] = make_pbr_mat(f"pr_cantina_{key}", self.tmp_dir, **self._specs[key])
        return self._mats[key]

    def _make_bottle_glass_spec(self, seed: int, deep_rgb: tuple[float, float, float], lit_rgb: tuple[float, float, float]) -> dict:
        S = 256
        yy, xx = np.mgrid[0:S, 0:S].astype(np.float32) / S
        n1 = fbm(S, S, seed, 4)
        n2 = fbm(S, S, seed + 31, 3)
        # Subtle blown-glass vertical thickness & liquid-level darkening toward bottom/center
        # Row 0 = V=1 (top/neck), Row S-1 = V=0 (base)
        v_coord = 1.0 - yy
        liquid_grad = np.clip((0.68 - v_coord) * 2.4, 0.0, 1.0)
        rim_sheen = np.exp(-((v_coord - 0.68) / 0.07) ** 2) * 0.35
        rib = 0.5 + 0.5 * np.sin(xx * math.tau * 12.0)

        albedo = np.zeros((S, S, 3), dtype=np.float32)
        for c in range(3):
            base_c = deep_rgb[c] * (0.65 + 0.35 * liquid_grad) + lit_rgb[c] * (0.35 * (1.0 - liquid_grad) + rim_sheen)
            albedo[:, :, c] = np.clip(base_c + (n1 - 0.5) * 0.045 + (rib - 0.5) * 0.018, 0.02, 0.68)

        hmap = np.clip(0.5 + (n2 - 0.5) * 0.14 + (rib - 0.5) * 0.08, 0.0, 1.0)
        orm = np.zeros((S, S, 3), dtype=np.float32)
        orm[:, :, 0] = np.clip(0.86 + 0.10 * n1, 0.72, 1.0)
        # Real glossy thick glass with subtle fingerprint/condensation roughness variation
        orm[:, :, 1] = np.clip(0.13 + 0.09 * n2 + 0.04 * (1.0 - liquid_grad), 0.10, 0.28)
        orm[:, :, 2] = 0.06  # Subtle dielectric glass specular reflectance
        return {
            "albedo": albedo,
            "normal": height_to_normal(hmap, strength=1.1),
            "orm": orm,
            "metallic": 1.0,
            "roughness": 1.0,
        }

    def _make_label_spec(self) -> dict:
        S = 512
        yy, xx = np.mgrid[0:S, 0:S].astype(np.float32) / S
        n1 = fbm(S, S, 412, 5)
        n2 = fbm(S, S, 439, 4)
        # Aged warm cream-parchment vintage cantina label with dark crimson & antique-gold framing
        albedo = np.zeros((S, S, 3), dtype=np.float32)
        parch = (0.64, 0.56, 0.43)
        for c in range(3):
            albedo[:, :, c] = parch[c] * (0.86 + 0.18 * n1)

        # Horizontal vintage trim bands (top & bottom of label)
        band_gold = ((yy > 0.06) & (yy < 0.13)) | ((yy > 0.87) & (yy < 0.94))
        band_crimson = ((yy > 0.15) & (yy < 0.21)) | ((yy > 0.79) & (yy < 0.85))
        for c, val in enumerate((0.58, 0.44, 0.20)):
            albedo[:, :, c] = np.where(band_gold, val * (0.88 + 0.15 * n2), albedo[:, :, c])
        for c, val in enumerate((0.40, 0.10, 0.10)):
            albedo[:, :, c] = np.where(band_crimson, val * (0.90 + 0.12 * n2), albedo[:, :, c])

        # Authentic Aurebesh liquor distillery typography across front & back of bottle label
        txt1 = render_aurebesh_text(S, S, "CORELLIAN", 0.06, 0.94, 0.52, 0.73, stroke=0.008)
        txt2 = render_aurebesh_text(S, S, "CITADEL RESERVE", 0.10, 0.90, 0.27, 0.44, stroke=0.006)
        ink = np.clip(txt1 + txt2, 0.0, 1.0)
        for c, val in enumerate((0.10, 0.07, 0.05)):
            albedo[:, :, c] = albedo[:, :, c] * (1.0 - ink * 0.88) + val * (ink * 0.88)

        albedo = np.clip(albedo, 0.04, 0.74)  # Strictly bloom-safe (<= 189/255)
        hmap = np.clip(0.5 + (n2 - 0.5) * 0.22 + band_gold.astype(np.float32) * 0.15 - ink * 0.08, 0.0, 1.0)
        orm = np.zeros((S, S, 3), dtype=np.float32)
        orm[:, :, 0] = np.clip(0.84 + 0.12 * n1, 0.70, 1.0)
        # Matte fibrous parchment paper (metallic gold trim only on border bands)
        orm[:, :, 1] = np.where(band_gold, 0.34, np.clip(0.80 + 0.10 * n2, 0.74, 0.92))
        orm[:, :, 2] = np.where(band_gold, 0.82, 0.0)
        return {
            "albedo": albedo,
            "normal": height_to_normal(hmap, strength=1.4),
            "orm": orm,
            "metallic": 1.0,
            "roughness": 1.0,
        }

    def _make_metal_spec(
        self,
        seed: int,
        base_rgb: tuple[float, float, float],
        rough_base: float,
        metal_val: float,
        panels: bool = True,
    ) -> dict:
        S = 512
        yy, xx = np.mgrid[0:S, 0:S].astype(np.float32) / S
        n1 = fbm(S, S, seed, 5)
        br = brushed_noise(S, S, seed + 17, horiz=True)
        hmap = 0.5 + (n1 - 0.5) * 0.20 + (br - 0.5) * 0.12
        seam = np.zeros((S, S), dtype=np.float32)
        if panels:
            for p in (0.25, 0.50, 0.75):
                seam = np.maximum(seam, (np.abs(yy - p) < 0.006).astype(np.float32))
                seam = np.maximum(seam, (np.abs(xx - p) < 0.005).astype(np.float32))
            # Subtle recessed rivets near seams
            for ry in (0.125, 0.375, 0.625, 0.875):
                for rx in (0.04, 0.29, 0.54, 0.79):
                    r2 = (xx - rx) ** 2 + (yy - ry) ** 2
                    hmap -= np.exp(-r2 / (0.009 ** 2)) * 0.22
        hmap = np.clip(hmap - seam * 0.32, 0.0, 1.0)
        albedo = np.zeros((S, S, 3), dtype=np.float32)
        wear = np.clip((n1 - 0.55) * 1.8, 0.0, 0.14)
        for c in range(3):
            albedo[:, :, c] = np.clip(base_rgb[c] * (0.84 + 0.24 * br + wear) * (1.0 - 0.42 * seam), 0.03, 0.72)
        orm = np.zeros((S, S, 3), dtype=np.float32)
        orm[:, :, 0] = np.clip(0.86 - 0.28 * seam + 0.10 * n1, 0.50, 1.0)
        orm[:, :, 1] = np.clip(rough_base + (n1 - 0.5) * 0.16 + 0.18 * seam, 0.18, 0.86)
        orm[:, :, 2] = np.clip(metal_val * (1.0 - 0.35 * seam), 0.0, 0.96)
        return {
            "albedo": albedo,
            "normal": height_to_normal(hmap, strength=2.2),
            "orm": orm,
            "metallic": 1.0,
            "roughness": 1.0,
        }

    def _make_sight_tube_spec(self, seed: int, rgb: tuple[float, float, float]) -> dict:
        """Bloom-safe backlit pressurized cantina beverage fluid canister (max RGB <= 190/255)."""
        S = 256
        yy, xx = np.mgrid[0:S, 0:S].astype(np.float32) / S
        n1 = fbm(S, S, seed, 4)
        # Subtle effervescent bubbles + meniscus fluid level at top 82%
        v_coord = 1.0 - yy
        filled = (v_coord < 0.84).astype(np.float32)
        meniscus = np.exp(-((v_coord - 0.84) / 0.025) ** 2)
        bubbles = np.clip((n1 - 0.68) * 3.8, 0.0, 1.0) * filled
        grad = 0.55 + 0.45 * np.sin(xx * math.tau * 2.0) * 0.15 + 0.30 * (1.0 - v_coord)

        albedo = np.zeros((S, S, 3), dtype=np.float32)
        emissive = np.zeros((S, S, 3), dtype=np.float32)
        for c in range(3):
            base = rgb[c] * (0.25 + 0.75 * filled) * grad + bubbles * 0.18 + meniscus * 0.20
            albedo[:, :, c] = np.clip(base, 0.04, 0.72)
            # Gentle smoky-cantina internal backlight (strictly bloom-safe at emissive_strength=0.70!)
            emissive[:, :, c] = np.clip(rgb[c] * (0.64 * filled + 0.34 * bubbles + 0.28 * meniscus), 0.0, 0.78)

        hmap = np.clip(0.5 + bubbles * 0.25 + (n1 - 0.5) * 0.14, 0.0, 1.0)
        orm = np.zeros((S, S, 3), dtype=np.float32)
        orm[:, :, 0] = np.clip(0.88 + 0.10 * n1, 0.74, 1.0)
        orm[:, :, 1] = np.clip(0.11 + 0.11 * n1 + 0.06 * bubbles, 0.08, 0.28)
        orm[:, :, 2] = np.clip(0.04 + 0.04 * (1.0 - filled), 0.02, 0.10)
        return {
            "albedo": albedo,
            "normal": height_to_normal(hmap, strength=1.4),
            "orm": orm,
            "emissive": emissive,
            "emissive_strength": 0.70,
            "metallic": 1.0,
            "roughness": 1.0,
        }

    def _make_pos_screen_spec(self) -> dict:
        """Bloom-safe Star Wars Cantina POS Tab & Drink Menu display (`512x512`, peak <= 190/255)."""
        S = 512
        yy, xx = np.mgrid[0:S, 0:S].astype(np.float32) / S
        albedo = np.zeros((S, S, 3), dtype=np.float32)
        emissive = np.zeros((S, S, 3), dtype=np.float32)
        # Deep smoky slate-navy CRT glass background with scanlines
        scan = 0.90 + 0.10 * np.sin(yy * S * 0.85)
        albedo[:, :, 0] = 0.04 * scan
        albedo[:, :, 1] = 0.09 * scan
        albedo[:, :, 2] = 0.12 * scan

        # Thin cyan perimeter border & divider lines
        border = ((xx < 0.045) | (xx > 0.955) | (yy < 0.055) | (yy > 0.945)) & (
            (xx > 0.025) & (xx < 0.975) & (yy > 0.03) & (yy < 0.97)
        )
        hdiv = (np.abs(yy - 0.22) < 0.008) & (xx > 0.05) & (xx < 0.95)
        vdiv = (np.abs(xx - 0.62) < 0.007) & (yy > 0.23) & (yy < 0.93)

        # Aurebesh drink menu headers & order lines
        hdr = render_aurebesh_text(S, S, "CANTINA TAB", 0.07, 0.93, 0.80, 0.92, stroke=0.007)
        r1 = render_aurebesh_text(S, S, "TARIS ALE", 0.07, 0.58, 0.62, 0.72, stroke=0.0055)
        r2 = render_aurebesh_text(S, S, "CORELLIAN", 0.07, 0.58, 0.46, 0.56, stroke=0.0055)
        r3 = render_aurebesh_text(S, S, "LUM RESERVE", 0.07, 0.58, 0.30, 0.40, stroke=0.0055)
        r4 = render_aurebesh_text(S, S, "CREDITS OK", 0.07, 0.58, 0.12, 0.22, stroke=0.0055)

        # Bar-graph stock gauges on right column
        bars = np.zeros((S, S), dtype=np.float32)
        for bi, (by0, by1, bx1) in enumerate([(0.29, 0.36, 0.90), (0.45, 0.52, 0.84), (0.61, 0.68, 0.92), (0.77, 0.84, 0.79)]):
            bars = np.maximum(bars, ((yy > by0) & (yy < by1) & (xx > 0.66) & (xx < bx1)).astype(np.float32))

        cyan_mask = np.clip(border.astype(np.float32) * 0.7 + hdiv.astype(np.float32) * 0.6 + vdiv.astype(np.float32) * 0.5 + r1 + r2 + r3, 0.0, 1.0)
        amber_mask = np.clip(hdr + r4 + bars * 0.85, 0.0, 1.0)

        # Strictly bloom-safe muted ice-cyan & warm amber
        cyan_rgb = (0.20, 0.58, 0.68)
        amber_rgb = (0.68, 0.46, 0.16)
        for c in range(3):
            sig = cyan_mask * cyan_rgb[c] + amber_mask * amber_rgb[c]
            albedo[:, :, c] = np.clip(albedo[:, :, c] + sig * 0.75, 0.02, 0.72)
            emissive[:, :, c] = np.clip(sig * 0.84, 0.0, 0.82)

        orm = np.zeros((S, S, 3), dtype=np.float32)
        orm[:, :, 0] = 0.96
        orm[:, :, 1] = np.clip(0.14 + 0.08 * (1.0 - scan), 0.10, 0.24)
        orm[:, :, 2] = 0.02
        return {
            "albedo": albedo,
            "orm": orm,
            "emissive": emissive,
            "emissive_strength": 0.70,
            "metallic": 1.0,
            "roughness": 1.0,
        }

    def _make_pazaak_atlas_spec(self) -> dict:
        """
        Crisp `1024x1024` KOTOR II Pazaak Card & Striated Deck Edge Atlas (4 cols x 2 rows = 8 tiles).
        Each tile is 256 x 512 px (matching 0.080 x 0.120 m card proportions with zero stretch!).
        Tile map (col 0..3 left->right, row 0 = top half V=[0.5..1.0], row 1 = bottom half V=[0.0..0.5]):
          (0,0): back    (ornate antique bronze & pewter Republic diamond mandala card back)
          (1,0): main_4  (emerald-jade Main Deck card '4')
          (2,0): main_7  (emerald-jade Main Deck card '7')
          (3,0): main_9  (emerald-jade Main Deck card '9')
          (0,1): plus_2  (deep cobalt-blue Side Deck '+2' card)
          (1,1): minus_3 (deep ruby-crimson Side Deck '-3' card)
          (2,1): flip_1  (split cobalt/crimson KOTOR II Flip '±1' card)
          (3,1): deck_edge (40 horizontal striated parchment card stack edges + subtle foil band)
        """
        W, H = 1024, 1024
        TW, TH = 256, 512
        albedo = np.zeros((H, W, 3), dtype=np.float32)
        rough = np.full((H, W), 0.82, dtype=np.float32)
        metal = np.zeros((H, W), dtype=np.float32)
        hmap = np.full((H, W), 0.50, dtype=np.float32)

        linen = fbm(H, W, 707, 5)
        yy_all, xx_all = np.mgrid[0:H, 0:W].astype(np.float32)
        weave = 0.5 + 0.25 * np.sin(xx_all * 0.9) * np.sin(yy_all * 0.9)

        def paint_card_tile(
            col: int,
            row: int,
            bg_rgb: tuple[float, float, float],
            accent_rgb: tuple[float, float, float],
            symbol: str | None = None,
            is_back: bool = False,
            is_flip: bool = False,
        ) -> None:
            x0, y0 = col * TW, row * TH
            ty, tx = np.mgrid[0:TH, 0:TW].astype(np.float32)
            u = (tx + 0.5) / TW
            v = (ty + 0.5) / TH
            tile_col = np.zeros((TH, TW, 3), dtype=np.float32)
            tile_r = np.full((TH, TW), 0.80, dtype=np.float32)
            tile_m = np.zeros((TH, TW), dtype=np.float32)
            tile_h = np.full((TH, TW), 0.50, dtype=np.float32)

            # Outer weathered dark charcoal-bronze cardstock margin
            outer = (u < 0.06) | (u > 0.94) | (v < 0.04) | (v > 0.96)
            trim = ((u >= 0.06) & (u <= 0.94) & (v >= 0.04) & (v <= 0.96)) & (
                (u < 0.095) | (u > 0.905) | (v < 0.065) | (v > 0.935)
            )
            inner_frame = ((u >= 0.13) & (u <= 0.87) & (v >= 0.11) & (v <= 0.89)) & (
                (u < 0.15) | (u > 0.85) | (v < 0.125) | (v > 0.875)
            )

            # Fill card body
            if is_flip:
                # Iconic KOTOR II split cobalt-blue (top-left) / crimson-red (bottom-right)
                diag = (u + v) < 1.0
                for c in range(3):
                    c_blue = (0.11, 0.25, 0.52)[c]
                    c_red = (0.50, 0.12, 0.14)[c]
                    tile_col[:, :, c] = np.where(diag, c_blue, c_red)
                # Diagonal gold divider bar
                dbar = np.abs((u + v) - 1.0) < 0.032
                for c, val in enumerate((0.62, 0.48, 0.20)):
                    tile_col[:, :, c] = np.where(dbar, val, tile_col[:, :, c])
                tile_m = np.where(dbar, 0.72, tile_m)
                tile_r = np.where(dbar, 0.34, tile_r)
            else:
                # Subtle radial vignette across card face
                rad = np.sqrt(((u - 0.5) * 1.1) ** 2 + ((v - 0.5) * 0.9) ** 2)
                vig = np.clip(1.08 - 0.32 * rad, 0.72, 1.08)
                for c in range(3):
                    tile_col[:, :, c] = bg_rgb[c] * vig

            if is_back:
                # Ornate KOTOR II bronze & pewter geometric diamond mandala back
                du = np.abs(u - 0.5)
                dv = np.abs(v - 0.5)
                d1 = np.abs(du / 0.30 + dv / 0.32 - 1.0) < 0.06
                d2 = np.abs(du / 0.18 + dv / 0.20 - 1.0) < 0.06
                cross = ((du < 0.025) & (dv < 0.34)) | ((dv < 0.018) & (du < 0.28))
                center_pip = (du / 0.09) ** 2 + (dv / 0.065) ** 2 < 1.0
                orn = d1 | d2 | cross | center_pip
                for c, val in enumerate(accent_rgb):
                    tile_col[:, :, c] = np.where(orn, val, tile_col[:, :, c])
                tile_m = np.where(orn, 0.74, tile_m)
                tile_r = np.where(orn, 0.36, tile_r)
                tile_h = np.where(orn, 0.62, tile_h)
            else:
                # Top & bottom dark slate KOTOR II header/footer bars
                hdr_bar = (v > 0.075) & (v < 0.18) & (u > 0.11) & (u < 0.89)
                ftr_bar = (v > 0.82) & (v < 0.925) & (u > 0.11) & (u < 0.89)
                for c, val in enumerate((0.10, 0.11, 0.13)):
                    tile_col[:, :, c] = np.where(hdr_bar | ftr_bar, val, tile_col[:, :, c])
                # Center recessed emblem medallion behind the numeral
                med = ((u - 0.5) / 0.34) ** 2 + ((v - 0.5) / 0.22) ** 2 < 1.0
                for c in range(3):
                    tile_col[:, :, c] = np.where(med, tile_col[:, :, c] * 0.68, tile_col[:, :, c])

                # Crisp bold center numeral + corner mini-pips
                g_canvas = np.zeros((TH, TW), dtype=np.float32)
                if symbol:
                    _draw_glyph_string(g_canvas, symbol, 0.20, 0.34, 0.80, 0.66, stroke=0.028)
                    # Small top-left and bottom-right corner indices
                    _draw_glyph_string(g_canvas, symbol, 0.14, 0.085, 0.42, 0.17, stroke=0.013)
                    _draw_glyph_string(g_canvas, symbol, 0.58, 0.83, 0.86, 0.915, stroke=0.013)
                # Subtle Aurebesh header flourish
                au_top = render_aurebesh_text(TH, TW, "PAZAAK", 0.46, 0.86, 0.83, 0.91, stroke=0.008)
                g_all = np.clip(g_canvas + au_top * 0.72, 0.0, 1.0)
                for c, val in enumerate(accent_rgb):
                    tile_col[:, :, c] = tile_col[:, :, c] * (1.0 - g_all) + val * g_all
                tile_r = tile_r * (1.0 - g_all * 0.35) + 0.42 * (g_all * 0.35)
                tile_h += g_all * 0.10

            # Outer border & metallic foil trim frame
            for c, val in enumerate((0.18, 0.16, 0.14)):
                tile_col[:, :, c] = np.where(outer, val, tile_col[:, :, c])
            for c, val in enumerate((0.56, 0.46, 0.28)):
                tile_col[:, :, c] = np.where(trim | inner_frame, val, tile_col[:, :, c])
            tile_m = np.where(trim | inner_frame, 0.68, tile_m)
            tile_r = np.where(trim | inner_frame, 0.38, tile_r)
            tile_h = np.where(trim, 0.58, tile_h)

            # Subtle worn cardstock linen grain
            ln = linen[y0 : y0 + TH, x0 : x0 + TW]
            wv = weave[y0 : y0 + TH, x0 : x0 + TW]
            for c in range(3):
                tile_col[:, :, c] = np.clip(tile_col[:, :, c] * (0.90 + 0.15 * ln) + (wv - 0.5) * 0.02, 0.03, 0.74)
            albedo[y0 : y0 + TH, x0 : x0 + TW] = tile_col
            rough[y0 : y0 + TH, x0 : x0 + TW] = np.clip(tile_r + (ln - 0.5) * 0.08, 0.26, 0.92)
            metal[y0 : y0 + TH, x0 : x0 + TW] = tile_m
            hmap[y0 : y0 + TH, x0 : x0 + TW] = np.clip(tile_h + (wv - 0.5) * 0.08, 0.0, 1.0)

        # Row 0 (top half -> UV V in [0.5..1.0])
        paint_card_tile(0, 0, (0.28, 0.22, 0.16), (0.62, 0.50, 0.30), is_back=True)
        paint_card_tile(1, 0, (0.12, 0.42, 0.22), (0.72, 0.74, 0.68), symbol="4")
        paint_card_tile(2, 0, (0.12, 0.42, 0.22), (0.72, 0.74, 0.68), symbol="7")
        paint_card_tile(3, 0, (0.12, 0.42, 0.22), (0.72, 0.74, 0.68), symbol="9")
        # Row 1 (bottom half -> UV V in [0.0..0.5])
        paint_card_tile(0, 1, (0.11, 0.26, 0.54), (0.72, 0.74, 0.76), symbol="+2")
        paint_card_tile(1, 1, (0.50, 0.12, 0.14), (0.74, 0.72, 0.70), symbol="-3")
        paint_card_tile(2, 1, (0.20, 0.20, 0.20), (0.74, 0.62, 0.28), symbol="±1", is_flip=True)

        # Tile (3, 1): Layered 40-card striated draw-deck edges
        x0, y0 = 3 * TW, 1 * TH
        ty, tx = np.mgrid[0:TH, 0:TW].astype(np.float32)
        stripes = 0.5 + 0.5 * np.sin((ty / TH) * math.tau * 38.0)
        ln = linen[y0 : y0 + TH, x0 : x0 + TW]
        for c, val in enumerate((0.56, 0.50, 0.41)):
            albedo[y0 : y0 + TH, x0 : x0 + TW, c] = np.clip(val * (0.68 + 0.36 * stripes) * (0.90 + 0.16 * ln), 0.08, 0.68)
        rough[y0 : y0 + TH, x0 : x0 + TW] = 0.84
        metal[y0 : y0 + TH, x0 : x0 + TW] = 0.0
        hmap[y0 : y0 + TH, x0 : x0 + TW] = np.clip(0.35 + 0.40 * stripes, 0.0, 1.0)

        orm = np.zeros((H, W, 3), dtype=np.float32)
        orm[:, :, 0] = np.clip(0.86 + 0.10 * linen, 0.72, 1.0)
        orm[:, :, 1] = rough
        orm[:, :, 2] = metal
        return {
            "albedo": albedo,
            "normal": height_to_normal(hmap, strength=1.8),
            "orm": orm,
            "metallic": 1.0,
            "roughness": 1.0,
        }

    def _build_specs(self) -> None:
        # 1. Glass bottle varieties (rich deep colors, glossy blown glass)
        self._specs["glass_amber"] = self._make_bottle_glass_spec(101, (0.34, 0.13, 0.03), (0.62, 0.32, 0.08))
        self._specs["glass_emerald"] = self._make_bottle_glass_spec(202, (0.06, 0.24, 0.11), (0.16, 0.46, 0.22))
        self._specs["glass_ruby"] = self._make_bottle_glass_spec(303, (0.32, 0.05, 0.08), (0.58, 0.14, 0.18))
        self._specs["glass_cobalt"] = self._make_bottle_glass_spec(404, (0.06, 0.15, 0.28), (0.16, 0.34, 0.54))
        self._specs["glass_tumbler"] = self._make_bottle_glass_spec(505, (0.16, 0.19, 0.22), (0.34, 0.40, 0.45))

        # 2. Bottle parchment labels & recessed drink fills
        self._specs["label_parchment"] = self._make_label_spec()
        self._specs["drink_amber"] = self._make_bottle_glass_spec(606, (0.48, 0.22, 0.04), (0.68, 0.38, 0.09))
        self._specs["drink_emerald"] = self._make_bottle_glass_spec(617, (0.12, 0.40, 0.20), (0.24, 0.56, 0.30))

        # 3. Hardware & bar metals / wood
        self._specs["brass_aged"] = self._make_metal_spec(701, (0.58, 0.44, 0.22), 0.30, 0.90, panels=False)
        self._specs["gunmetal_bar"] = self._make_metal_spec(712, (0.22, 0.24, 0.27), 0.42, 0.78, panels=True)
        self._specs["steel_grate"] = self._make_metal_spec(723, (0.36, 0.39, 0.42), 0.34, 0.88, panels=False)
        self._specs["copper_pipe"] = self._make_metal_spec(734, (0.56, 0.30, 0.19), 0.32, 0.90, panels=False)
        self._specs["enamel_crimson"] = self._make_metal_spec(745, (0.48, 0.10, 0.10), 0.22, 0.15, panels=False)
        self._specs["enamel_cobalt"] = self._make_metal_spec(756, (0.10, 0.24, 0.48), 0.22, 0.15, panels=False)
        self._specs["walnut_cradle"] = self._make_metal_spec(767, (0.22, 0.13, 0.08), 0.62, 0.02, panels=False)
        self._specs["chit_gold"] = self._make_metal_spec(778, (0.64, 0.50, 0.20), 0.26, 0.92, panels=False)
        self._specs["chit_silver"] = self._make_metal_spec(789, (0.56, 0.59, 0.62), 0.26, 0.92, panels=False)

        # 4. Bloom-safe backlit fluid sight tubes & POS display
        self._specs["sight_amber"] = self._make_sight_tube_spec(801, (0.68, 0.40, 0.12))
        self._specs["sight_teal"] = self._make_sight_tube_spec(812, (0.16, 0.54, 0.62))
        self._specs["pos_screen"] = self._make_pos_screen_spec()

        # 5. Crisp 1024x1024 Pazaak Card & Striated Deck Atlas
        self._specs["pazaak_atlas"] = self._make_pazaak_atlas_spec()


# ==============================================================================
# 2. ZERO-DEFECT CLOSED-MANIFOLD GEOMETRY PRIMITIVES (0% INVERTED UVS, 0 DEGEN)
# ==============================================================================

def _add_lathe(
    bm: bmesh.types.BMesh,
    base_pos: Vector,
    profile: list[tuple[float, float]],
    segs: int = 14,
    yaw: float = 0.0,
    cap_bot: bool = True,
    cap_top: bool = True,
    u_tile: float = 1.0,
    v_min: float = 0.0,
    v_max: float = 1.0,
) -> None:
    """
    Revolves `(radius, z)` profile around +Z starting at `base_pos`.
    All radii clamped >= 0.002 m so zero-area degenerate triangles are mathematically impossible.
    Radial disc end-caps guarantee 0% inverted UVs and 0 red backfaces!
    """
    sub = bmesh.new()
    uv_layer = sub.loops.layers.uv.verify()
    # Parameterize V by cumulative 2D profile arc length so flat horizontal rims never produce 0-area UV strips!
    arc = [0.0]
    for i in range(1, len(profile)):
        dr = max(profile[i][0], 0.002) - max(profile[i - 1][0], 0.002)
        dz = profile[i][1] - profile[i - 1][1]
        arc.append(arc[-1] + max(math.hypot(dr, dz), 1e-4))
    arc_tot = max(arc[-1], 1e-4)

    rings: list[list[bmesh.types.BMVert]] = []
    vs_norm: list[float] = []
    for idx, (r, z) in enumerate(profile):
        rr = max(r, 0.002)
        ring = []
        for s in range(segs):
            a = yaw + (s / segs) * math.tau
            p = base_pos + Vector((math.cos(a) * rr, math.sin(a) * rr, z))
            ring.append(sub.verts.new(p))
        rings.append(ring)
        vs_norm.append(v_min + (arc[idx] / arc_tot) * (v_max - v_min))

    for ri in range(len(rings) - 1):
        r0 = rings[ri]
        r1 = rings[ri + 1]
        v0 = vs_norm[ri]
        v1 = vs_norm[ri + 1]
        for s in range(segs):
            ns = (s + 1) % segs
            u0 = (s / segs) * u_tile
            u1 = ((s + 1) / segs) * u_tile
            f = sub.faces.new((r0[s], r0[ns], r1[ns], r1[s]))
            for lp, uv in zip(f.loops, ((u0, v0), (u1, v0), (u1, v1), (u0, v1))):
                lp[uv_layer].uv = uv

    if cap_bot:
        vc = sub.verts.new(base_pos + Vector((0.0, 0.0, profile[0][1])))
        for s in range(segs):
            ns = (s + 1) % segs
            f = sub.faces.new((rings[0][ns], rings[0][s], vc))
            a0 = (ns / segs) * math.tau
            a1 = (s / segs) * math.tau
            for lp, uv in zip(
                f.loops,
                (
                    (0.5 + 0.42 * math.cos(a0), 0.5 + 0.42 * math.sin(a0)),
                    (0.5 + 0.42 * math.cos(a1), 0.5 + 0.42 * math.sin(a1)),
                    (0.5, 0.5),
                ),
            ):
                lp[uv_layer].uv = uv

    if cap_top:
        vc = sub.verts.new(base_pos + Vector((0.0, 0.0, profile[-1][1])))
        for s in range(segs):
            ns = (s + 1) % segs
            f = sub.faces.new((rings[-1][s], rings[-1][ns], vc))
            a0 = (s / segs) * math.tau
            a1 = (ns / segs) * math.tau
            for lp, uv in zip(
                f.loops,
                (
                    (0.5 + 0.42 * math.cos(a0), 0.5 + 0.42 * math.sin(a0)),
                    (0.5 + 0.42 * math.cos(a1), 0.5 + 0.42 * math.sin(a1)),
                    (0.5, 0.5),
                ),
            ):
                lp[uv_layer].uv = uv

    bmesh.ops.recalc_face_normals(sub, faces=sub.faces)
    ensure_positive_uvs(sub)
    _merge_sub(bm, sub, recalc=False)


def _add_bevel_box(
    bm: bmesh.types.BMesh,
    center: Vector,
    size: tuple[float, float, float],
    rot_euler: tuple[float, float, float] = (0.0, 0.0, 0.0),
    bevel: float = 0.006,
    bevel_segs: int = 1,
    uv_scale: float = 1.0,
) -> None:
    sub = bmesh.new()
    bmesh.ops.create_cube(sub, size=1.0)
    for v in sub.verts:
        v.co.x *= size[0]
        v.co.y *= size[1]
        v.co.z *= size[2]
    if bevel > 1e-5:
        max_b = min(size[0], size[1], size[2]) * 0.35
        bmesh.ops.bevel(
            sub,
            geom=list(sub.edges),
            offset=min(bevel, max_b),
            segments=bevel_segs,
            affect="EDGES",
            clamp_overlap=True,
        )
    rot_m = Euler(rot_euler, "XYZ").to_matrix().to_4x4()
    xform = Matrix.Translation(center) @ rot_m
    bmesh.ops.transform(sub, matrix=xform, verts=sub.verts)
    bmesh.ops.recalc_face_normals(sub, faces=sub.faces)
    auto_box_uv(sub, scale=uv_scale)
    ensure_positive_uvs(sub)
    _merge_sub(bm, sub, recalc=False)


def _add_tube(
    bm: bmesh.types.BMesh,
    pts: list[Vector],
    radii: list[float],
    segs: int = 10,
    cap_start: bool = True,
    cap_end: bool = True,
) -> None:
    """Closed parallel-transport swept tube with radial disc end-caps (0% inverted UVs, 0 degen)."""
    sub = bmesh.new()
    uv_layer = sub.loops.layers.uv.verify()
    rings: list[list[bmesh.types.BMVert]] = []
    cum_len = [0.0]
    for i in range(1, len(pts)):
        cum_len.append(cum_len[-1] + (pts[i] - pts[i - 1]).length)

    t0 = (pts[1] - pts[0]).normalized()
    ref = Vector((1.0, 0.0, 0.0)) if abs(t0.x) < 0.85 else Vector((0.0, 1.0, 0.0))
    u_vec = (ref - t0 * ref.dot(t0)).normalized()
    v_vec = t0.cross(u_vec).normalized()
    prev_t = t0

    for idx, (p, r) in enumerate(zip(pts, radii)):
        if idx == 0:
            t = (pts[1] - pts[0]).normalized()
        elif idx == len(pts) - 1:
            t = (pts[-1] - pts[-2]).normalized()
        else:
            t = (pts[idx + 1] - pts[idx - 1]).normalized()
        if idx > 0:
            rot = prev_t.rotation_difference(t)
            u_vec = (rot @ u_vec).normalized()
            v_vec = t.cross(u_vec).normalized()
            prev_t = t
        rr = max(r, 0.002)
        ring = []
        for s in range(segs):
            a = (s / segs) * math.tau
            co = p + (u_vec * math.cos(a) + v_vec * math.sin(a)) * rr
            ring.append(sub.verts.new(co))
        rings.append(ring)

    tot_l = max(cum_len[-1], 1e-4)
    for i in range(len(rings) - 1):
        r0, r1 = rings[i], rings[i + 1]
        v0, v1 = cum_len[i] / tot_l, cum_len[i + 1] / tot_l
        for s in range(segs):
            ns = (s + 1) % segs
            u0, u1 = s / segs, (s + 1) / segs
            f = sub.faces.new((r0[s], r0[ns], r1[ns], r1[s]))
            for lp, uv in zip(f.loops, ((u0, v0), (u1, v0), (u1, v1), (u0, v1))):
                lp[uv_layer].uv = uv

    if cap_start:
        vc = sub.verts.new(pts[0])
        for s in range(segs):
            ns = (s + 1) % segs
            f = sub.faces.new((rings[0][ns], rings[0][s], vc))
            a0, a1 = (ns / segs) * math.tau, (s / segs) * math.tau
            for lp, uv in zip(
                f.loops,
                (
                    (0.5 + 0.42 * math.cos(a0), 0.5 + 0.42 * math.sin(a0)),
                    (0.5 + 0.42 * math.cos(a1), 0.5 + 0.42 * math.sin(a1)),
                    (0.5, 0.5),
                ),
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
                (
                    (0.5 + 0.42 * math.cos(a0), 0.5 + 0.42 * math.sin(a0)),
                    (0.5 + 0.42 * math.cos(a1), 0.5 + 0.42 * math.sin(a1)),
                    (0.5, 0.5),
                ),
            ):
                lp[uv_layer].uv = uv

    bmesh.ops.recalc_face_normals(sub, faces=sub.faces)
    ensure_positive_uvs(sub)
    _merge_sub(bm, sub, recalc=False)


# ==============================================================================
# 3. BARWARE & TABLEWARE BUILDERS (`pr_tel_cantina_barware.glb` & `tableware`)
# ==============================================================================

def _add_bottle_tall(
    bm_glass: bmesh.types.BMesh,
    bm_label: bmesh.types.BMesh,
    bm_brass: bmesh.types.BMesh,
    pos: Vector,
    yaw: float,
) -> None:
    """Slender 0.44m Corellian / Alderaanian Vintage decanter bottle."""
    prof = [
        (0.042, 0.000),
        (0.048, 0.014),
        (0.050, 0.055),
        (0.049, 0.195),
        (0.046, 0.245),
        (0.032, 0.295),
        (0.019, 0.340),
        (0.018, 0.398),
        (0.022, 0.412),
        (0.017, 0.420),
    ]
    _add_lathe(bm_glass, pos, prof, segs=12, yaw=yaw)
    # Recessed parchment belly label band (slightly proud of glass body by 1.2mm -> zero Z-fighting!)
    _add_lathe(bm_label, pos, [(0.0508, 0.068), (0.0510, 0.188)], segs=12, yaw=yaw, cap_bot=False, cap_top=False)
    # Foil capsule collar & turned brass cork stopper
    cap_prof = [
        (0.020, 0.365),
        (0.021, 0.402),
        (0.024, 0.416),
        (0.021, 0.436),
        (0.016, 0.442),
    ]
    _add_lathe(bm_brass, pos, cap_prof, segs=12, yaw=yaw)


def _add_bottle_med(
    bm_glass: bmesh.types.BMesh,
    bm_label: bmesh.types.BMesh,
    bm_brass: bmesh.types.BMesh,
    pos: Vector,
    yaw: float,
) -> None:
    """Sculpted 0.366m Tarisian Ale / Telos Liqueur bottle with stepped shoulder rings."""
    prof = [
        (0.044, 0.000),
        (0.051, 0.016),
        (0.050, 0.165),
        (0.053, 0.182),  # Star Wars molded shoulder ridge
        (0.046, 0.205),
        (0.029, 0.255),
        (0.019, 0.295),
        (0.018, 0.335),
        (0.022, 0.348),
        (0.017, 0.354),
    ]
    _add_lathe(bm_glass, pos, prof, segs=12, yaw=yaw)
    _add_lathe(bm_label, pos, [(0.0518, 0.048), (0.0518, 0.156)], segs=12, yaw=yaw, cap_bot=False, cap_top=False)
    cap_prof = [
        (0.020, 0.312),
        (0.022, 0.348),
        (0.020, 0.364),
        (0.015, 0.368),
    ]
    _add_lathe(bm_brass, pos, cap_prof, segs=12, yaw=yaw)


def _add_bottle_squat(
    bm_glass: bmesh.types.BMesh,
    bm_label: bmesh.types.BMesh,
    bm_brass: bmesh.types.BMesh,
    pos: Vector,
    yaw: float,
) -> None:
    """Broad-shouldered 0.287m Corellian Reserve / Hutt Rum faceted decanter."""
    prof = [
        (0.050, 0.000),
        (0.056, 0.018),
        (0.056, 0.145),
        (0.051, 0.180),
        (0.032, 0.208),
        (0.022, 0.225),
        (0.021, 0.255),
        (0.026, 0.264),
    ]
    _add_lathe(bm_glass, pos, prof, segs=10, yaw=yaw)  # Faceted 10-sided luxury decanter!
    _add_lathe(bm_label, pos, [(0.0572, 0.042), (0.0572, 0.138)], segs=10, yaw=yaw, cap_bot=False, cap_top=False)
    cap_prof = [
        (0.023, 0.244),
        (0.028, 0.262),
        (0.030, 0.278),
        (0.024, 0.288),
    ]
    _add_lathe(bm_brass, pos, cap_prof, segs=10, yaw=yaw)


def _add_mug(
    bm_tumbler: bmesh.types.BMesh,
    bm_brass: bmesh.types.BMesh,
    bm_drink: bmesh.types.BMesh,
    pos: Vector,
    yaw: float,
    with_handle: bool = True,
) -> None:
    """Heavy beveled 0.125m Star Wars cantina tankard/tumbler with concave interior & drink fill."""
    # Closed-manifold double-walled cup profile (outside up -> rim -> inside down -> inner floor)
    prof = [
        (0.042, 0.000),
        (0.048, 0.012),
        (0.047, 0.032),
        (0.050, 0.114),
        (0.049, 0.125),
        (0.044, 0.125),
        (0.042, 0.088),
    ]
    _add_lathe(bm_tumbler, pos, prof, segs=12, yaw=yaw)
    # Brushed brass industrial base collar ring
    _add_lathe(bm_brass, pos, [(0.0492, 0.008), (0.0492, 0.026)], segs=12, yaw=yaw, cap_bot=False, cap_top=False)
    # Recessed amber/stout liquid level inside mug
    _add_lathe(bm_drink, pos, [(0.042, 0.086), (0.0425, 0.098)], segs=12, yaw=yaw, cap_bot=False, cap_top=True)
    if with_handle:
        d = Vector((math.cos(yaw), math.sin(yaw), 0.0))
        pts = [
            pos + d * 0.046 + Vector((0.0, 0.0, 0.098)),
            pos + d * 0.068 + Vector((0.0, 0.0, 0.092)),
            pos + d * 0.070 + Vector((0.0, 0.0, 0.058)),
            pos + d * 0.064 + Vector((0.0, 0.0, 0.034)),
            pos + d * 0.045 + Vector((0.0, 0.0, 0.030)),
        ]
        _add_tube(bm_brass, pts, [0.007, 0.0065, 0.0065, 0.0065, 0.007], segs=6)


def _add_highball(
    bm_tumbler: bmesh.types.BMesh,
    bm_drink: bmesh.types.BMesh,
    pos: Vector,
    yaw: float,
) -> None:
    """Tall tapered 0.113m faceted cantina highball glass with drink fill."""
    prof = [
        (0.024, 0.000),
        (0.027, 0.014),
        (0.032, 0.106),
        (0.031, 0.113),
        (0.027, 0.113),
        (0.025, 0.082),
    ]
    _add_lathe(bm_tumbler, pos, prof, segs=10, yaw=yaw)
    _add_lathe(bm_drink, pos, [(0.025, 0.080), (0.0265, 0.090)], segs=10, yaw=yaw, cap_bot=False, cap_top=True)


def _add_shot(
    bm_tumbler: bmesh.types.BMesh,
    bm_drink: bmesh.types.BMesh,
    pos: Vector,
    yaw: float,
) -> None:
    """Heavy-base 0.067m Corellian shot glass with amber spirit meniscus."""
    prof = [
        (0.022, 0.000),
        (0.024, 0.014),
        (0.028, 0.062),
        (0.027, 0.067),
        (0.023, 0.067),
        (0.021, 0.044),
    ]
    _add_lathe(bm_tumbler, pos, prof, segs=10, yaw=yaw)
    _add_lathe(bm_drink, pos, [(0.021, 0.042), (0.023, 0.051)], segs=10, yaw=yaw, cap_bot=False, cap_top=True)


def _build_barware_set(
    cache: CantinaMaterialCache,
    items: list[tuple[float, float, float, str, str]],
    offset: tuple[float, float, float],
    prefix: str,
    seed: int,
) -> list[bpy.types.Object]:
    rng = random.Random(seed)
    bms = {
        "glass_amber": bmesh.new(),
        "glass_emerald": bmesh.new(),
        "glass_ruby": bmesh.new(),
        "glass_cobalt": bmesh.new(),
        "label_parchment": bmesh.new(),
        "brass_aged": bmesh.new(),
        "glass_tumbler": bmesh.new(),
        "drink_amber": bmesh.new(),
        "drink_emerald": bmesh.new(),
    }
    glass_keys = ("glass_amber", "glass_emerald", "glass_ruby", "glass_cobalt")
    ox, oy, oz = offset

    for idx, (cx, cy, z0, kind, node_name) in enumerate(items):
        p = Vector((cx - ox, cy - oy, z0 - oz))
        # Overhead barback bottles face -Y (outward toward bar) with organic +/- 18deg label angle!
        if node_name in ("Object21", "Object28"):
            yaw = -math.pi * 0.5 + rng.uniform(-0.32, 0.32)
        else:
            yaw = rng.uniform(0.0, math.tau)

        if kind == "tall":
            gk = glass_keys[(idx * 3 + 1) % 4]
            _add_bottle_tall(bms[gk], bms["label_parchment"], bms["brass_aged"], p, yaw)
        elif kind == "med":
            gk = glass_keys[(idx * 3 + 2) % 4]
            _add_bottle_med(bms[gk], bms["label_parchment"], bms["brass_aged"], p, yaw)
        elif kind == "squat":
            gk = glass_keys[(idx * 3) % 4]
            _add_bottle_squat(bms[gk], bms["label_parchment"], bms["brass_aged"], p, yaw)
        elif kind == "mug":
            dk = "drink_amber" if idx % 3 != 0 else "drink_emerald"
            # Under-counter stacked mugs omit handles to avoid crowding adjacent racks
            has_h = node_name not in ("Object22", "Object23")
            _add_mug(bms["glass_tumbler"], bms["brass_aged"], bms[dk], p, yaw, with_handle=has_h)
        elif kind == "highball":
            dk = "drink_emerald" if idx % 2 == 0 else "drink_amber"
            _add_highball(bms["glass_tumbler"], bms[dk], p, yaw)
        else:
            _add_shot(bms["glass_tumbler"], bms["drink_amber"], p, yaw)

    objs = []
    for k, bm in bms.items():
        if len(bm.verts) == 0:
            bm.free()
            continue
        smooth = k not in ("brass_aged",)
        obj = make_mesh_obj(f"{prefix}_{k}", bm, cache.get(k), smooth=smooth)
        if obj is not None:
            objs.append(obj)
    return objs


def build_pr_tel_cantina_barware(cache: CantinaMaterialCache) -> list[bpy.types.Object]:
    return _build_barware_set(cache, BAR_ITEMS, BARWARE_OFFSET, "cantina_bar", seed=2071)


def build_pr_tel_cantina_tableware(cache: CantinaMaterialCache) -> list[bpy.types.Object]:
    return _build_barware_set(cache, TABLE_ITEMS, TABLEWARE_OFFSET, "cantina_tbl", seed=2072)


# ==============================================================================
# 4. BAR HARDWARE HERO ASSET (`pr_tel_cantina_bar_hw.glb`)
# ==============================================================================

def build_pr_tel_cantina_bar_hw(cache: CantinaMaterialCache) -> list[bpy.types.Object]:
    """
    Replaces 3 standalone low-poly bar hardware assemblies in `207tel_1`:
      A) Left-end IG-88-inspired Pressurized Beverage Dispenser Tower (`GR_Bar1..3`, `GR_Duct`)
      B) Left-end 4-Spigot Draft Tap Console & Drip Grate (`Object13..15`)
      C) Bartender's Countertop POS Order Terminal (`Box02`, `Object34`)
    """
    ox, oy, oz = BAR_HW_OFFSET
    bm_gun = bmesh.new()
    bm_brass = bmesh.new()
    bm_steel = bmesh.new()
    bm_copper = bmesh.new()
    bm_amber = bmesh.new()
    bm_teal = bmesh.new()
    bm_ecrim = bmesh.new()
    bm_ecob = bmesh.new()
    bm_pos = bmesh.new()

    def P(x: float, y: float, z: float) -> Vector:
        return Vector((x - ox, y - oy, z - oz))

    # ------------------------------------------------------------------
    # A) IG-88-INSPIRED PRESSURIZED BEVERAGE DISPENSER TOWER (GR_Bar1..3, GR_Duct)
    # ------------------------------------------------------------------
    # Stepped heavy base pedestal (GR_Bar1[0]: X=[-0.395,+0.039], Y=[+11.866,+12.367], Z=[10.648,11.004])
    cx_t, cy_t = -0.225, 12.116
    ped_prof = [
        (0.245, 0.000),
        (0.250, 0.048),
        (0.215, 0.072),
        (0.205, 0.285),
        (0.238, 0.315),
        (0.240, 0.356),
    ]
    _add_lathe(bm_gun, P(cx_t, cy_t, 10.648), ped_prof, segs=16)
    _add_lathe(bm_brass, P(cx_t, cy_t, 10.648), [(0.254, 0.042), (0.254, 0.064)], segs=16, cap_bot=False, cap_top=False)
    _add_lathe(bm_brass, P(cx_t, cy_t, 10.648), [(0.244, 0.312), (0.244, 0.340)], segs=16, cap_bot=False, cap_top=False)

    # Main IG-88 ribbed central beverage drum (GR_Bar3: c=(-0.225, 12.116), Z=[11.004, 12.023], R<=0.30m)
    drum_prof = [
        (0.285, 0.000),
        (0.305, 0.040),
        (0.305, 0.195),
        (0.278, 0.215),
        (0.278, 0.365),
        (0.302, 0.385),
        (0.302, 0.620),
        (0.275, 0.640),
        (0.275, 0.785),
        (0.298, 0.805),
        (0.290, 0.915),
        (0.255, 0.975),
        (0.185, 1.015),
    ]
    _add_lathe(bm_gun, P(cx_t, cy_t, 11.004), drum_prof, segs=20)
    # Turned antique brass compression bands & cooling collar rings around the drum
    for bz in (11.05, 11.22, 11.40, 11.63, 11.81, 11.95):
        _add_lathe(bm_brass, P(cx_t, cy_t, bz), [(0.310, 0.0), (0.310, 0.026)], segs=20, cap_bot=False, cap_top=False)
    # Iconic Mos Eisley / IG-88 vertical cooling flutes & recessed glow bands around upper crown
    for si in range(8):
        ang = (si / 8.0) * math.tau + 0.2
        rx = cx_t + math.cos(ang) * 0.295
        ry = cy_t + math.sin(ang) * 0.295
        _add_bevel_box(bm_steel, P(rx, ry, 11.50), (0.028, 0.042, 0.74), rot_euler=(0.0, 0.0, ang), bevel=0.004)
    # Subtle recessed backlit fluid level ring on drum waist
    _add_lathe(bm_amber, P(cx_t, cy_t, 11.70), [(0.281, 0.0), (0.281, 0.055)], segs=20, cap_bot=False, cap_top=False)

    # Rear twin-canister manifold housing (GR_Bar1[1]: X=[-0.884,-0.535], Y=[+11.936,+12.295], Z=[11.004,11.929])
    _add_bevel_box(bm_gun, P(-0.71, 12.116, 11.06), (0.34, 0.36, 0.11), bevel=0.010)
    _add_bevel_box(bm_gun, P(-0.56, 12.116, 11.50), (0.09, 0.35, 0.85), bevel=0.008)
    _add_bevel_box(bm_brass, P(-0.71, 12.116, 11.94), (0.32, 0.36, 0.055), bevel=0.008)

    # Twin backlit pressurized glass canisters (GR_Bar2: c=(-0.695, 12.027) & (-0.695, 12.213), Z=[11.108, 12.008])
    for ci, (cy_c, bm_fluid) in enumerate([(12.027, bm_amber), (12.213, bm_teal)]):
        # Brass lower/upper pressure endcaps + backlit borosilicate glass column
        _add_lathe(bm_brass, P(-0.695, cy_c, 11.108), [(0.078, 0.0), (0.080, 0.068), (0.074, 0.082)], segs=16)
        _add_lathe(bm_fluid, P(-0.695, cy_c, 11.186), [(0.068, 0.0), (0.068, 0.720)], segs=16)
        _add_lathe(bm_brass, P(-0.695, cy_c, 11.902), [(0.074, 0.0), (0.080, 0.016), (0.078, 0.074), (0.054, 0.104)], segs=16)
        # 3 protective brass guard rods + mid clamping ring per canister
        _add_lathe(bm_steel, P(-0.695, cy_c, 11.53), [(0.076, 0.0), (0.076, 0.024)], segs=16, cap_bot=False, cap_top=False)
        for gi in range(3):
            ga = (gi / 3.0) * math.tau + 0.5
            _add_tube(
                bm_steel,
                [
                    P(-0.695 + math.cos(ga) * 0.074, cy_c + math.sin(ga) * 0.074, 11.17),
                    P(-0.695 + math.cos(ga) * 0.074, cy_c + math.sin(ga) * 0.074, 11.92),
                ],
                [0.005, 0.005],
                segs=6,
            )
        # Curved copper high-pressure feed pipe looping from canister top into central drum
        _add_tube(
            bm_copper,
            [
                P(-0.695, cy_c, 11.98),
                P(-0.680, cy_c, 12.035),
                P(-0.480, cy_c, 12.035),
                P(-0.360, cy_c, 11.94),
            ],
            [0.014, 0.014, 0.014, 0.014],
            segs=8,
        )

    # Dispenser front spigot & weighted tap handle (GR_Duct: X=[+0.061,+0.348], Y=[+12.083,+12.162], Z=[11.097,11.521])
    _add_lathe(bm_brass, P(0.08, 12.122, 11.21), [(0.042, 0.0), (0.036, 0.075)], segs=12)
    _add_tube(
        bm_brass,
        [
            P(0.05, 12.122, 11.255),
            P(0.165, 12.122, 11.250),
            P(0.205, 12.122, 11.205),
            P(0.212, 12.122, 11.115),
        ],
        [0.022, 0.018, 0.015, 0.012],
        segs=10,
    )
    # Angled tap pull lever + crimson enamel handle knob
    _add_tube(
        bm_steel,
        [
            P(0.135, 12.122, 11.270),
            P(0.225, 12.122, 11.395),
            P(0.295, 12.122, 11.475),
        ],
        [0.011, 0.010, 0.013],
        segs=8,
    )
    _add_tube(
        bm_ecrim,
        [P(0.245, 12.122, 11.418), P(0.325, 12.122, 11.510)],
        [0.015, 0.019],
        segs=10,
    )

    # ------------------------------------------------------------------
    # B) LEFT-END 4-SPIGOT DRAFT TAP CONSOLE & DRIP GRATE (Object13..15)
    # ------------------------------------------------------------------
    # Main beveled chiller cabinet body (Object15: X=[-0.917,+0.026], Y=[+10.692,+11.516], Z=[10.534,11.246])
    # Lower full-width base plinth supporting the drip tray
    _add_bevel_box(bm_gun, P(-0.445, 11.104, 10.602), (0.940, 0.822, 0.136), bevel=0.010)
    # Upper rear chiller tower housing (behind the drip tray: X=[-0.917, -0.330])
    _add_bevel_box(bm_gun, P(-0.624, 11.104, 10.955), (0.586, 0.820, 0.580), bevel=0.012)
    # Brushed bronze top counter cap & side trim moldings
    _add_bevel_box(bm_brass, P(-0.624, 11.104, 11.242), (0.594, 0.828, 0.024), bevel=0.005)
    for ly in (10.75, 10.92, 11.28, 11.46):
        _add_bevel_box(bm_steel, P(-0.624, ly, 10.95), (0.598, 0.016, 0.44), bevel=0.003)

    # Recessed Perforated Stainless Steel Drip Grate Tray (Object14[0]: X=[-0.331,+0.026], Y=[10.693,11.516], Z=10.674)
    _add_bevel_box(bm_steel, P(-0.152, 11.104, 10.678), (0.354, 0.818, 0.018), bevel=0.004)
    # Raised stainless rim rails + crisp drain louver slats across the drip tray
    _add_bevel_box(bm_brass, P(0.018, 11.104, 10.694), (0.018, 0.822, 0.020), bevel=0.003)
    for sy_i in range(18):
        sy = 10.725 + (sy_i / 17.0) * 0.758
        _add_bevel_box(bm_gun, P(-0.158, sy, 10.690), (0.310, 0.016, 0.008), bevel=0.002)

    # Raised Brass & Gunmetal Tap Manifold Bar (Object13: X=[-0.331,-0.236], Y=[10.739,11.470], Z=[11.075,11.195])
    _add_bevel_box(bm_gun, P(-0.284, 11.104, 11.135), (0.098, 0.736, 0.122), bevel=0.008)
    _add_bevel_box(bm_brass, P(-0.236, 11.104, 11.135), (0.014, 0.710, 0.096), bevel=0.003)

    # 4 Sculpted Curved Brass Draft Spigots + Colored Enamel Pull Handles (exact Object14 Y positions!)
    tap_ys = (10.848, 11.004, 11.154, 11.365)
    tap_toppers = (bm_ecrim, bm_amber, bm_ecob, bm_teal)
    for ty, bm_top in zip(tap_ys, tap_toppers):
        # Brass escutcheon collar on manifold face
        _add_tube(bm_brass, [P(-0.236, ty, 11.135), P(-0.195, ty, 11.135)], [0.028, 0.022], segs=10)
        # Curved brass tap nozzle arching out (+X) and down toward drip tray
        _add_tube(
            bm_brass,
            [
                P(-0.215, ty, 11.135),
                P(-0.140, ty, 11.132),
                P(-0.115, ty, 11.095),
                P(-0.112, ty, 11.015),
            ],
            [0.016, 0.014, 0.012, 0.010],
            segs=8,
        )
        # Lever pivot boss + angled stainless lever + colored ceramic tap pull grip
        _add_tube(
            bm_steel,
            [
                P(-0.165, ty, 11.148),
                P(-0.195, ty, 11.245),
                P(-0.245, ty, 11.320),
            ],
            [0.009, 0.008, 0.010],
            segs=8,
        )
        _add_tube(
            bm_top,
            [
                P(-0.225, ty, 11.292),
                P(-0.278, ty, 11.385),
                P(-0.292, ty, 11.410),
            ],
            [0.013, 0.017, 0.012],
            segs=10,
        )

    # ------------------------------------------------------------------
    # C) BARTENDER'S COUNTERTOP POS ORDER TERMINAL (Box02 + Object34)
    # Exact vanilla bounds: X=[+2.845,+3.118], Y=[+14.242,+14.523], Z=[+10.999,+11.078]
    # ------------------------------------------------------------------
    px, py, pz = 2.982, 14.382, 11.000
    # Lower weighted chamfered gunmetal chassis base resting flush on counter
    _add_bevel_box(bm_gun, P(px, py, pz + 0.022), (0.272, 0.278, 0.044), bevel=0.007)
    # Angled upper console housing tilted slightly toward bartender (-Y)
    _add_bevel_box(bm_gun, P(px, py + 0.010, pz + 0.048), (0.256, 0.236, 0.036), rot_euler=(-0.18, 0.0, 0.0), bevel=0.006)
    # Antique brass protective side bumper rails & credit-chit reader slot
    _add_bevel_box(bm_brass, P(px - 0.132, py + 0.006, pz + 0.044), (0.014, 0.252, 0.044), bevel=0.003)
    _add_bevel_box(bm_brass, P(px + 0.132, py + 0.006, pz + 0.044), (0.014, 0.252, 0.044), bevel=0.003)
    # Tactile key strip along front (-Y) bartender edge
    for ki in range(5):
        kx = px - 0.072 + ki * 0.036
        _add_bevel_box(bm_steel, P(kx, py - 0.102, pz + 0.049), (0.024, 0.018, 0.010), rot_euler=(-0.18, 0.0, 0.0), bevel=0.002)

    # Crisp planar Aurebesh POS Display Quad inset cleanly into angled top bezel (positive UV area!)
    sub_scr = bmesh.new()
    uv_l = sub_scr.loops.layers.uv.verify()
    sw, sd = 0.106, 0.088
    # Local quad tilted -0.18 rad around X so top faces +Z/-Y toward bartender
    rot_s = Euler((-0.18, 0.0, 0.0), "XYZ").to_matrix()
    ctr_s = P(px, py + 0.022, pz + 0.0685)
    corners = [
        ctr_s + rot_s @ Vector((-sw, -sd, 0.0)),
        ctr_s + rot_s @ Vector((+sw, -sd, 0.0)),
        ctr_s + rot_s @ Vector((+sw, +sd, 0.0)),
        ctr_s + rot_s @ Vector((-sw, +sd, 0.0)),
    ]
    svs = [sub_scr.verts.new(c) for c in corners]
    # Add 4mm thin backing plate so screen is a closed manifold slab (0 backfaces!)
    n_dn = rot_s @ Vector((0.0, 0.0, -0.006))
    svb = [sub_scr.verts.new(c + n_dn) for c in corners]
    f_top = sub_scr.faces.new((svs[0], svs[1], svs[2], svs[3]))
    for lp, uv in zip(f_top.loops, ((0.0, 0.0), (1.0, 0.0), (1.0, 1.0), (0.0, 1.0))):
        lp[uv_l].uv = uv
    f_bot = sub_scr.faces.new((svb[0], svb[3], svb[2], svb[1]))
    for lp, uv in zip(f_bot.loops, ((0.0, 0.0), (0.05, 0.0), (0.05, 0.05), (0.0, 0.05))):
        lp[uv_l].uv = uv
    for i in range(4):
        ni = (i + 1) % 4
        fs = sub_scr.faces.new((svb[i], svb[ni], svs[ni], svs[i]))
        for lp, uv in zip(fs.loops, ((0.0, 0.0), (0.05, 0.0), (0.05, 0.05), (0.0, 0.05))):
            lp[uv_l].uv = uv
    bmesh.ops.recalc_face_normals(sub_scr, faces=sub_scr.faces)
    ensure_positive_uvs(sub_scr)
    _merge_sub(bm_pos, sub_scr, recalc=False)

    objs = []
    parts = [
        ("bar_hw_gunmetal", bm_gun, "gunmetal_bar", False),
        ("bar_hw_brass", bm_brass, "brass_aged", True),
        ("bar_hw_steel", bm_steel, "steel_grate", True),
        ("bar_hw_copper", bm_copper, "copper_pipe", True),
        ("bar_hw_sight_amber", bm_amber, "sight_amber", True),
        ("bar_hw_sight_teal", bm_teal, "sight_teal", True),
        ("bar_hw_enamel_crim", bm_ecrim, "enamel_crimson", True),
        ("bar_hw_enamel_cob", bm_ecob, "enamel_cobalt", True),
        ("bar_hw_pos_screen", bm_pos, "pos_screen", False),
    ]
    for name, bm, mat_k, sm in parts:
        if len(bm.verts) == 0:
            bm.free()
            continue
        obj = make_mesh_obj(name, bm, cache.get(mat_k), smooth=sm)
        if obj is not None:
            objs.append(obj)
    return objs


# ==============================================================================
# 5. PAZAAK DECK & TABLE SPREAD (`pr_env_pazaak_deck.glb` -> `plc_pazaak`)
# ==============================================================================

_PAZAAK_TILES: dict[str, tuple[float, float, float, float]] = {
    # (u0, v0, u1, v1) in Blender UV space (V=1 top row, V=0 bottom row)
    "back": (0.004, 0.504, 0.246, 0.996),
    "main_4": (0.254, 0.504, 0.496, 0.996),
    "main_7": (0.504, 0.504, 0.746, 0.996),
    "main_9": (0.754, 0.504, 0.996, 0.996),
    "plus_2": (0.004, 0.004, 0.246, 0.496),
    "minus_3": (0.254, 0.004, 0.496, 0.496),
    "flip_1": (0.504, 0.004, 0.746, 0.496),
    "deck_edge": (0.754, 0.004, 0.996, 0.496),
}


def _add_pazaak_card_3d(
    bm: bmesh.types.BMesh,
    cx: float,
    cy: float,
    z0: float,
    length: float,
    width: float,
    thick: float,
    yaw_deg: float,
    tile_name: str,
    side_tile: str = "deck_edge",
    side_v_span: float = 0.08,
) -> None:
    """
    Closed-manifold 3D Pazaak card / deck stack with exact upright tile UV mapping!
    In vanilla `plc_pazaak`, length=0.120 along local X, width=0.080 along local Y.
    Our atlas tiles are portrait (256x512 -> width along U, length along V), so we rotate
    the top-face UV mapping cleanly 90deg so numerals read crisply along the card's length!
    """
    sub = bmesh.new()
    uv_l = sub.loops.layers.uv.verify()
    hl, hw = length * 0.5, width * 0.5
    rot = Euler((0.0, 0.0, math.radians(yaw_deg)), "XYZ").to_matrix()
    ctr = Vector((cx, cy, z0))

    # 8 corners (bottom z=0, top z=thick)
    pts_b = [
        ctr + rot @ Vector((-hl, -hw, 0.0)),
        ctr + rot @ Vector((+hl, -hw, 0.0)),
        ctr + rot @ Vector((+hl, +hw, 0.0)),
        ctr + rot @ Vector((-hl, +hw, 0.0)),
    ]
    pts_t = [
        ctr + rot @ Vector((-hl, -hw, thick)),
        ctr + rot @ Vector((+hl, -hw, thick)),
        ctr + rot @ Vector((+hl, +hw, thick)),
        ctr + rot @ Vector((-hl, +hw, thick)),
    ]
    vb = [sub.verts.new(p) for p in pts_b]
    vt = [sub.verts.new(p) for p in pts_t]

    u0, v0, u1, v1 = _PAZAAK_TILES[tile_name]
    # Top face (+Z): map portrait tile cleanly along card length (X = V top->bot, Y = U left->right)
    # CCW order (vt0, vt1, vt2, vt3): UVs ((u0, v1), (u0, v0), (u1, v0), (u1, v1)) -> signed area = +(u1-u0)*(v1-v0) > 0!
    f_top = sub.faces.new((vt[0], vt[1], vt[2], vt[3]))
    for lp, uv in zip(f_top.loops, ((u0, v1), (u0, v0), (u1, v0), (u1, v1))):
        lp[uv_l].uv = uv

    # Bottom face (-Z): card back UV with strictly positive area
    bu0, bv0, bu1, bv1 = _PAZAAK_TILES["back"]
    f_bot = sub.faces.new((vb[0], vb[3], vb[2], vb[1]))
    for lp, uv in zip(f_bot.loops, ((bu0, bv0), (bu1, bv0), (bu1, bv1), (bu0, bv1))):
        lp[uv_l].uv = uv

    # 4 Side walls mapped to striated parchment cardstock edge strip
    su0, sv0, su1, sv1 = _PAZAAK_TILES[side_tile]
    sv_hi = sv0 + (sv1 - sv0) * side_v_span
    for i in range(4):
        ni = (i + 1) % 4
        fs = sub.faces.new((vb[i], vb[ni], vt[ni], vt[i]))
        for lp, uv in zip(fs.loops, ((su0, sv0), (su1, sv0), (su1, sv_hi), (su0, sv_hi))):
            lp[uv_l].uv = uv

    bmesh.ops.recalc_face_normals(sub, faces=sub.faces)
    ensure_positive_uvs(sub)
    _merge_sub(bm, sub, recalc=False)


def _add_credit_chit(bm: bmesh.types.BMesh, cx: float, cy: float, z0: float, yaw_deg: float) -> None:
    """Beveled octagonal Star Wars Republic Credit Ingot (`2.6 x 1.8 x 0.34 cm`)."""
    _add_bevel_box(
        bm,
        Vector((cx, cy, z0 + 0.0018)),
        (0.026, 0.017, 0.0036),
        rot_euler=(0.0, 0.0, math.radians(yaw_deg)),
        bevel=0.0012,
        uv_scale=8.0,
    )


def build_pr_env_pazaak_deck(cache: CantinaMaterialCache) -> list[bpy.types.Object]:
    """
    Replaces 32-face `plc_pazaak` (`0.788 x 0.542 x 0.040 m`, grounded at `Z=0.0`).
    """
    bm_cards = bmesh.new()
    bm_cradle = bmesh.new()
    bm_brass = bmesh.new()
    bm_gold = bmesh.new()
    bm_silver = bmesh.new()

    # 1. All 11 individual beveled 3D Pazaak cards at exact vanilla coordinates & orientations
    for cx, cy, z0, yaw_deg, tile in PAZAAK_CARDS:
        _add_pazaak_card_3d(bm_cards, cx, cy, z0, 0.120, 0.080, 0.0024, yaw_deg, tile, side_v_span=0.06)

    # 2. Main Draw Deck Stack inside oiled-walnut & antique-brass Pazaak cradle at (-0.0440, -0.2295)
    dx, dy = -0.0440, -0.2295
    # Cradle floor pad (4mm thick, flush at Z=0.0)
    _add_bevel_box(bm_cradle, Vector((dx, dy, 0.0022)), (0.128, 0.088, 0.0044), bevel=0.0015, uv_scale=4.0)
    # 3 low cradle retaining walls (leaving +Y thumb-draw notch open!) + antique brass corner clasps
    _add_bevel_box(bm_cradle, Vector((dx, dy - 0.043, 0.015)), (0.128, 0.006, 0.026), bevel=0.0015, uv_scale=4.0)
    _add_bevel_box(bm_cradle, Vector((dx - 0.063, dy - 0.004, 0.015)), (0.006, 0.082, 0.026), bevel=0.0015, uv_scale=4.0)
    _add_bevel_box(bm_cradle, Vector((dx + 0.063, dy - 0.004, 0.015)), (0.006, 0.082, 0.026), bevel=0.0015, uv_scale=4.0)
    for sx in (-0.062, +0.062):
        for sy in (-0.042, +0.036):
            _add_bevel_box(bm_brass, Vector((dx + sx, dy + sy, 0.016)), (0.012, 0.012, 0.028), bevel=0.0018, uv_scale=6.0)

    # Striated 34mm main draw deck seated cleanly in cradle (Z=[0.0044, 0.0365]) + top slightly askew draw card!
    _add_pazaak_card_3d(bm_cards, dx, dy, 0.0044, 0.118, 0.078, 0.0322, 0.0, "back", side_v_span=0.95)
    _add_pazaak_card_3d(bm_cards, dx + 0.002, dy + 0.003, 0.0368, 0.118, 0.078, 0.0024, 3.2, "back", side_v_span=0.06)

    # 3. Two tidy miniature ante stacks of octagonal Republic Credit Chits strictly inside vanilla XY bounds
    # Gold stack near left player hand
    for ci, yaw in enumerate((12.0, -5.0, 24.0, 8.0)):
        _add_credit_chit(bm_gold, -0.215 + (ci % 2) * 0.002, -0.145, ci * 0.0037, yaw)
    _add_credit_chit(bm_gold, -0.180, -0.165, 0.0, -32.0)
    # Silver stack near right side
    for ci, yaw in enumerate((-18.0, 6.0, -9.0)):
        _add_credit_chit(bm_silver, +0.185, -0.095 + (ci % 2) * 0.002, ci * 0.0037, yaw)
    _add_credit_chit(bm_silver, +0.215, -0.075, 0.0, 41.0)

    objs = []
    for name, bm, mat_k, sm in [
        ("pazaak_cards", bm_cards, "pazaak_atlas", False),
        ("pazaak_cradle", bm_cradle, "walnut_cradle", False),
        ("pazaak_brass", bm_brass, "brass_aged", False),
        ("pazaak_chits_gold", bm_gold, "chit_gold", False),
        ("pazaak_chits_silver", bm_silver, "chit_silver", False),
    ]:
        if len(bm.verts) == 0:
            bm.free()
            continue
        obj = make_mesh_obj(name, bm, cache.get(mat_k), smooth=sm)
        if obj is not None:
            objs.append(obj)
    return objs


# ==============================================================================
# 6. MAIN DRIVER
# ==============================================================================

def main() -> None:
    import argparse

    argv = sys.argv[sys.argv.index("--") + 1 :] if "--" in sys.argv else []
    ap = argparse.ArgumentParser(description="Build Telos Cantina Barware, Hardware & Pazaak Deck GLBs")
    ap.add_argument("--pack-dir", type=Path, default=REPO_ROOT / "pack")
    ap.add_argument("--only", type=str, default="", help="Optional comma-separated GLB stems to build")
    args = ap.parse_args(argv)
    only_stems = {s.strip() for s in args.only.split(",") if s.strip()} if args.only else None

    models_dir = args.pack_dir.resolve() / "models"
    builders = [
        # Room-space models keep exact unshifted coordinates (`target_min_z=None`)!
        ("pr_tel_cantina_barware.glb", build_pr_tel_cantina_barware, None),
        ("pr_tel_cantina_tableware.glb", build_pr_tel_cantina_tableware, None),
        ("pr_tel_cantina_bar_hw.glb", build_pr_tel_cantina_bar_hw, None),
        # Placeable Pazaak deck grounds cleanly at Z=0.0!
        ("pr_env_pazaak_deck.glb", build_pr_env_pazaak_deck, 0.0),
    ]
    with tempfile.TemporaryDirectory(prefix="pr_cantina_bar_") as tmp:
        cache = CantinaMaterialCache(Path(tmp))
        for fname, fn, min_z in builders:
            if only_stems and Path(fname).stem not in only_stems:
                continue
            clear_scene()
            cache.reset_for_scene()
            objs = fn(cache)
            out_path = models_dir / fname
            bmin, bmax = export_odyssey_glb(objs, out_path, target_min_z=min_z)
            sz = tuple(bmax[i] - bmin[i] for i in range(3))
            kb = out_path.stat().st_size / 1024.0
            print(
                f"  [OK] {fname:30s} | {kb:7.1f} KB | "
                f"size=({sz[0]:.3f},{sz[1]:.3f},{sz[2]:.3f}) "
                f"X=[{bmin[0]:+.3f},{bmax[0]:+.3f}] Y=[{bmin[1]:+.3f},{bmax[1]:+.3f}] Z=[{bmin[2]:+.3f},{bmax[2]:+.3f}]"
            )


if __name__ == "__main__":
    main()
