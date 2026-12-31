#!/usr/bin/env python3
"""
Project Redemption -- Telos IV Surface (`231tel`) Colossal Ithorian Atmospheric Restoration Shields
Clean-room Blender 4.5 + NumPy generator for:
  1. `pack/models/pr_tel_surf_shield_pylon.glb`   (22.38 x 22.38 x 111.91 m monumental 1024px weathered Ithorian pylon)
  2. `pack/models/pr_tel_surf_shield_ray.glb`     (120.00 x 120.00 x 340.00 m 360-deg volumetric soaring atmospheric beam)
  3. `pack/models/pr_tel_surf_shield_curtain.glb` (98.00 x 19.55 x 235.00 m sweeping 4-edge feathered true-hex curtain)

Also writes crisp standalone pack textures under `pack/textures/pr_tel_surf_shield_*.png` for
runtime additive atmospheric beam / sun-shaft overlays (`engine/render/src/restoration_shields.rs`).

Engineering & Lore Standards (3951 BBY KOTOR II Telos IV Restoration Zone):
  - Native KOTOR II +Z-up (`export_yup=False`, `extras.odyssey_z_up = true`), grounded cleanly at `Z = 0.0`.
  - 0% inverted UV triangles (`meshscope --uv-check`), 0 degenerate faces, 0 red backfaces on solid geometry.
  - Strictly bloom-safe (`glow.rs` green/blue ceiling <= 0.815 sRGB) with recessed dark-gunmetal louvers
    framing every glowing cyan/emerald-gold plasma channel (zero unframed flat neon rectangles!).
  - Full GPU-animated `uv_scroll`, `pulse_hz`, and `emissive_boost` glTF material extras consumed natively
    by `redeemed_glb.rs` + `redeemed_pbr.wgsl`.

Usage:
  "C:\\Program Files\\Blender Foundation\\Blender 4.5\\blender.exe" --background -t 4 `
      --python tools/assets/build_telos_surface_shields.py -- --pack-dir C:\\Users\\Jack\\project-redemption\\pack
"""

from __future__ import annotations

import argparse
import math
import sys
import tempfile
from pathlib import Path

import bmesh
import bpy
import numpy as np
from mathutils import Euler, Matrix, Vector

_ASSETS_DIR = str(Path(__file__).resolve().parent)
if _ASSETS_DIR not in sys.path:
    sys.path.insert(0, _ASSETS_DIR)

from build_env_pbr_lib import (  # noqa: E402
    auto_box_uv,
    brushed_noise,
    clear_scene,
    ensure_positive_uvs,
    export_odyssey_glb,
    fbm,
    height_to_normal,
    make_pbr_mat,
    save_png,
)


# ---------------------------------------------------------------------------
# True Seamless Equilateral Hexagonal Lattice SDF (Exact Periodic Aspect!)
# ---------------------------------------------------------------------------

def _true_hex_edge_dist(u: np.ndarray, v: np.ndarray, cols: int, rows: int) -> np.ndarray:
    """Exact seamless periodic regular-hexagon distance-to-border in [0, 1] (0 = hex border, 1 = cell center).
    On a physical mesh of width W and height H, pick `rows ~ round(cols * (H / W) / sqrt(3))` so
    every hexagon is geometrically equilateral on the rendered 3D surface!"""
    # Rectangular tile period is (1.0, sqrt(3)) in hex-space -> scales (cols, rows) tile seamlessly!
    px = u * float(cols)
    py = v * float(rows) * 1.7320508

    # Staggered sublattice A centered at (0, 0) mod (1, sqrt(3))
    ax = (px % 1.0) - 0.5
    ay = (py % 1.7320508) - 0.8660254
    # Staggered sublattice B shifted by (0.5, sqrt(3)/2)
    bx = ((px + 0.5) % 1.0) - 0.5
    by = ((py + 0.8660254) % 1.7320508) - 0.8660254

    # Exact Euclidean distance to nearest hexagon center on each sublattice
    da2 = ax * ax + ay * ay
    db2 = bx * bx + by * by
    use_a = da2 <= db2
    dx = np.where(use_a, np.abs(ax), np.abs(bx))
    dy = np.where(use_a, np.abs(ay), np.abs(by))

    # Signed hex radius (apothem = 0.5): max(dx, 0.5*dx + (sqrt(3)/2)*dy) == 0.5 on exact hex edge!
    hex_r = np.maximum(dx, dx * 0.5 + dy * 0.8660254)
    border_dist = np.clip((0.5 - hex_r) * 2.0, 0.0, 1.0)
    return border_dist


# ---------------------------------------------------------------------------
# Procedural Texture Generators (512-1024 px, Zero Flat Colors, Bloom-Safe)
# ---------------------------------------------------------------------------

class ShieldMaterialCache:
    """Clean-room weathered 3951 BBY Ithorian atmospheric megastructure PBR materials."""

    def __init__(self, tmp_dir: Path, tex_out_dir: Path | None = None):
        self.tmp_dir = tmp_dir
        self.tex_out_dir = tex_out_dir
        self._specs: dict[str, dict] = {}
        self._mats: dict[str, bpy.types.Material] = {}
        self._build_specs()

    def reset_for_scene(self) -> None:
        self._mats.clear()

    def get(self, key: str) -> bpy.types.Material:
        if key not in self._mats:
            self._mats[key] = make_pbr_mat(f"pr_tel_shield_{key}", self.tmp_dir, **self._specs[key])
        return self._mats[key]

    def _export_pack_tex(self, filename: str, arr: np.ndarray) -> None:
        if self.tex_out_dir is not None:
            save_png(self.tex_out_dir / filename, arr)

    def _build_specs(self) -> None:
        # -------------------------------------------------------------------
        # 1. Weathered 1024px Coastal Ithorian/Republic Brushed Titanium-Durasteel Hull
        #    (Sleek monumental Star Wars bulkhead plates, crisp beveled seams & rivets,
        #     recessed inspection hatches, coastal salt-spray drip streaks & vent scorching --
        #     ZERO pixel-static sparkle and ZERO brick-bond masonry!)
        # -------------------------------------------------------------------
        S = 1024
        yy, xx = np.mgrid[0:S, 0:S].astype(np.float32) / S
        br_v = brushed_noise(S, S, 23101, horiz=False)
        br_h = brushed_noise(S, S, 23107, horiz=True)
        n_wear = fbm(S, S, 23113, octaves=6)
        n_fine = fbm(S, S, 23117, octaves=7)
        n_salt = fbm(S, S, 23119, octaves=5)

        # Monumental 2x3 orthogonal Star Wars industrial armor bulkhead plating (NOT masonry bricks!)
        row_id = np.floor(yy * 3.0).astype(np.int32)
        col_id = np.floor(xx * 2.0).astype(np.int32)

        seam_y = np.zeros((S, S), dtype=np.float32)
        bevel_y = np.zeros((S, S), dtype=np.float32)
        for yp in (0.0, 0.3333, 0.6667):
            dy = np.minimum(np.abs(yy - yp), 1.0 - np.abs(yy - yp)) * S
            seam_y = np.maximum(seam_y, np.exp(-((dy / 2.8) ** 2)))
            bevel_y = np.maximum(bevel_y, np.exp(-(((dy - 5.0) / 2.4) ** 2)))
        seam_x = np.zeros((S, S), dtype=np.float32)
        bevel_x = np.zeros((S, S), dtype=np.float32)
        for xp in (0.0, 0.50):
            dx = np.minimum(np.abs(xx - xp), 1.0 - np.abs(xx - xp)) * S
            seam_x = np.maximum(seam_x, np.exp(-((dx / 3.0) ** 2)))
            bevel_x = np.maximum(bevel_x, np.exp(-(((dx - 5.2) / 2.4) ** 2)))
        # Subtle secondary horizontal flange groove mid-plate
        sub_y = np.zeros((S, S), dtype=np.float32)
        for yp in (0.1667, 0.50, 0.8333):
            dy = np.minimum(np.abs(yy - yp), 1.0 - np.abs(yy - yp)) * S
            sub_y = np.maximum(sub_y, np.exp(-((dy / 1.9) ** 2)) * 0.65)
        seams = np.maximum(np.maximum(seam_y, seam_x * 0.94), sub_y)
        bevel_hi = np.clip(np.maximum(bevel_y, bevel_x * 0.85) * (1.0 - seams), 0.0, 1.0)

        # Sleek recessed armored inspection panel inset on one primary bulkhead
        hx = np.abs(xx - 0.25) * S
        hy = np.abs(yy - 0.50) * S
        hatch_edge = np.clip(
            np.maximum(
                np.exp(-((np.abs(hx - 78.0)) / 2.6) ** 2) * (hy < 54.0),
                np.exp(-((np.abs(hy - 52.0)) / 2.6) ** 2) * (hx < 80.0),
            ),
            0.0,
            1.0,
        )
        seams = np.maximum(seams, hatch_edge * 0.92)
        hatch_in = ((hx < 74.0) & (hy < 48.0)).astype(np.float32)

        # Distinct weathered Star Wars bulkhead alloy contrast (large monumental plates, NOT small bricks!)
        plate_hash = ((col_id * 3 + row_id * 5) % 4).astype(np.float32) - 1.5
        plate_tint = plate_hash * 0.058 - hatch_in * 0.095

        # Precision flush-recessed durasteel anchor rivets along major plate borders
        rivet_bump = np.zeros((S, S), dtype=np.float32)
        rivet_pit = np.zeros((S, S), dtype=np.float32)
        for ry in (0.022, 0.311, 0.355, 0.644, 0.688, 0.978):
            dy_r = (yy - ry) * S
            if np.min(np.abs(dy_r)) > 16.0:
                continue
            for ri in range(14):
                rx = (ri + 0.5) / 14.0
                dx_r = ((xx - rx + 0.5) % 1.0 - 0.5) * S
                d2 = dx_r * dx_r + dy_r * dy_r
                rivet_bump = np.maximum(rivet_bump, np.exp(-d2 / 7.5))
                rivet_pit = np.maximum(rivet_pit, np.exp(-((np.sqrt(d2) - 4.4) / 1.7) ** 2))

        # Coastal Telos salt-spray oxidation & rain-grime streaks descending cleanly from seams & rivets
        drip_src = np.clip((seam_y + rivet_pit * 0.55 - 0.25) * 2.4, 0.0, 1.0)
        drip = drip_src.copy()
        for step in range(1, 46):
            drip = np.maximum(drip, np.roll(drip_src, step * 3, axis=0) * (0.955 ** step))
        salt_grime = drip * np.clip((n_salt - 0.26) * 2.4, 0.0, 1.0) * (0.45 + 0.55 * br_v)
        # Thermal exhaust scorching near mid-plate vent seam + bare burnished titanium edge wear!
        scorch = np.clip((n_wear - 0.38) * 2.6, 0.0, 1.0) * np.exp(-(((yy - 0.50) / 0.16) ** 2)) * 0.52
        edge_chip = np.clip((n_fine - 0.54) * 3.8, 0.0, 1.0) * (bevel_hi * 0.95 + 0.22) * (1.0 - seams)

        grain = 0.78 * br_v + 0.22 * br_h
        h_tit = np.clip(
            0.56
            + 0.12 * grain
            + 0.07 * n_fine
            - 0.58 * seams
            + 0.14 * bevel_hi
            + 0.28 * rivet_bump
            - 0.22 * rivet_pit
            - 0.09 * hatch_in
            - 0.06 * salt_grime,
            0.02,
            0.98,
        )

        # Gleaming weathered brushed titanium-durasteel (clean metallic sheen + crisp dark panel seams + coastal streaks!)
        mod_t = (
            0.88
            + 0.32 * (grain - 0.48)
            + 0.24 * (n_wear - 0.5)
            + plate_tint
            - 0.52 * seams
            - 0.30 * rivet_pit
            + 0.18 * bevel_hi
            + 0.16 * edge_chip
            - 0.34 * salt_grime
            - 0.38 * scorch
        )
        tit_r = np.clip(0.58 * mod_t + 0.06 * rivet_bump + 0.05 * salt_grime * (1.0 - scorch) - 0.05 * scorch, 0.05, 0.79)
        tit_g = np.clip(0.60 * mod_t + 0.06 * rivet_bump + 0.02 * salt_grime - 0.06 * scorch, 0.05, 0.79)
        tit_b = np.clip(0.59 * mod_t + 0.05 * rivet_bump - 0.03 * salt_grime - 0.06 * scorch, 0.05, 0.78)
        tit_alb = np.stack([tit_r, tit_g, tit_b], axis=-1).astype(np.float32)
        tit_orm = np.stack([
            np.clip(0.96 - 0.58 * seams - 0.32 * rivet_pit - 0.24 * salt_grime - 0.20 * scorch, 0.24, 1.0),
            np.clip(0.28 + 0.18 * (1.0 - grain) + 0.28 * seams + 0.28 * salt_grime + 0.24 * scorch - 0.16 * edge_chip - 0.12 * bevel_hi, 0.16, 0.86),
            np.clip(0.86 - 0.34 * seams - 0.36 * salt_grime - 0.28 * scorch + 0.12 * edge_chip, 0.24, 0.94),
        ], axis=-1).astype(np.float32)
        self._specs["titanium"] = dict(
            albedo=tit_alb,
            normal=height_to_normal(h_tit, strength=18.0),
            orm=tit_orm,
        )

        # -------------------------------------------------------------------
        # 2. Weathered 1024px Dark Forged Anodized Gunmetal Chassis & Louvers (Smooth Brushed Steel!)
        # -------------------------------------------------------------------
        br_g = brushed_noise(S, S, 23201, horiz=True)
        n_g = fbm(S, S, 23209, octaves=6)
        n_gf = fbm(S, S, 23213, octaves=7)
        rib_g = (0.5 + 0.5 * np.sin(yy * math.tau * 24.0)) ** 1.5 * 0.16
        seam_gy = np.zeros((S, S), dtype=np.float32)
        for yp in (0.0, 0.3333, 0.6667):
            dy = np.minimum(np.abs(yy - yp), 1.0 - np.abs(yy - yp)) * S
            seam_gy = np.maximum(seam_gy, np.exp(-((dy / 3.0) ** 2)))
        seam_gx = np.zeros((S, S), dtype=np.float32)
        for xp in (0.0, 0.50):
            dx = np.minimum(np.abs(xx - xp), 1.0 - np.abs(xx - xp)) * S
            seam_gx = np.maximum(seam_gx, np.exp(-((dx / 3.0) ** 2)))
        seam_g = np.maximum(seam_gy, seam_gx * 0.90)
        g_bevel = np.clip(
            np.maximum(
                np.exp(-(((np.minimum(np.abs(yy - 0.3333), np.abs(yy - 0.6667)) * S - 5.2) / 2.4) ** 2)),
                np.exp(-(((np.minimum(np.abs(xx - 0.5), 1.0 - np.abs(xx - 0.5)) * S - 5.2) / 2.4) ** 2)),
            ) * (1.0 - seam_g),
            0.0,
            1.0,
        )
        g_wear = np.clip((n_gf - 0.52) * 3.6, 0.0, 1.0)
        g_plate = (((np.floor(xx * 2.0).astype(np.int32) * 3 + np.floor(yy * 3.0).astype(np.int32) * 5) % 4).astype(np.float32) - 1.5) * 0.10

        h_gun = np.clip(
            0.54 + 0.11 * br_g + 0.07 * n_gf + rib_g - 0.50 * seam_g + 0.22 * rivet_bump - 0.16 * rivet_pit,
            0.02,
            0.98,
        )
        mod_g = 0.80 + 0.38 * br_g + 0.28 * (n_g - 0.45) + g_plate + 0.20 * rib_g + 0.42 * g_wear + 0.34 * g_bevel - 0.54 * seam_g - 0.28 * rivet_pit
        gun_alb = np.clip(
            np.stack([0.18 * mod_g + 0.07 * g_wear + 0.05 * rivet_bump, 0.205 * mod_g + 0.07 * g_wear + 0.05 * rivet_bump, 0.24 * mod_g + 0.08 * g_wear + 0.05 * rivet_bump], axis=-1),
            0.02,
            0.56,
        ).astype(np.float32)
        gun_orm = np.stack([
            np.clip(0.92 - 0.54 * seam_g - 0.24 * rivet_pit + 0.08 * n_g, 0.26, 1.0),
            np.clip(0.32 + 0.22 * (1.0 - br_g) + 0.26 * seam_g - 0.16 * g_wear - 0.12 * g_bevel, 0.16, 0.84),
            np.clip(0.84 - 0.30 * seam_g + 0.12 * g_wear, 0.38, 0.94),
        ], axis=-1).astype(np.float32)
        self._specs["gunmetal"] = dict(
            albedo=gun_alb,
            normal=height_to_normal(h_gun, strength=22.0),
            orm=gun_orm,
        )

        # -------------------------------------------------------------------
        # 3. Weathered 1024px Ithorian Brushed Champagne-Bronze Condenser Alloy (Smooth Metallic + Verdigris!)
        # -------------------------------------------------------------------
        br_b = brushed_noise(S, S, 23301, horiz=True)
        n_b = fbm(S, S, 23311, octaves=6)
        n_bf = fbm(S, S, 23317, octaves=7)
        verdigris = np.clip(((n_b - 0.54) * 2.3 + seam_g * 0.65 + rivet_pit * 0.55) * 0.68, 0.0, 0.78)
        burnish = np.clip((n_bf - 0.60) * 3.5, 0.0, 1.0) * (1.0 - seam_g) * (1.0 - verdigris)
        h_brz = np.clip(
            0.54 + 0.11 * br_b + 0.06 * n_bf - 0.46 * seam_g + 0.24 * rivet_bump - 0.16 * rivet_pit,
            0.02,
            0.98,
        )
        mod_b = 0.86 + 0.24 * br_b + 0.16 * (n_b - 0.5) + 0.18 * burnish - 0.38 * seam_g
        brz_r = np.clip(0.63 * mod_b * (1.0 - verdigris) + 0.14 * verdigris, 0.08, 0.79)
        brz_g = np.clip(0.48 * mod_b * (1.0 - verdigris) + 0.40 * verdigris, 0.08, 0.68)
        brz_b = np.clip(0.24 * mod_b * (1.0 - verdigris) + 0.36 * verdigris, 0.06, 0.52)
        brz_orm = np.stack([
            np.clip(0.94 - 0.48 * seam_g - 0.22 * verdigris, 0.30, 1.0),
            np.clip(0.22 + 0.18 * (1.0 - br_b) + 0.46 * verdigris + 0.20 * seam_g - 0.12 * burnish, 0.14, 0.86),
            np.clip(0.91 - 0.68 * verdigris - 0.26 * seam_g, 0.18, 0.96),
        ], axis=-1).astype(np.float32)
        self._specs["bronze"] = dict(
            albedo=np.stack([brz_r, brz_g, brz_b], axis=-1).astype(np.float32),
            normal=height_to_normal(h_brz, strength=25.0),
            orm=brz_orm,
        )

        # -------------------------------------------------------------------
        # 4. Rough 1024px Cast Coastal Duracrete / Fractured Basalt Plinth (Coarse Organic Stone, Zero Static!)
        # -------------------------------------------------------------------
        n_c1 = fbm(S, S, 23401, octaves=6)
        n_c2 = fbm(S, S, 23407, octaves=7)
        n_c3 = fbm(S, S, 23419, octaves=7)
        n_crack = np.abs(fbm(S, S, 23413, octaves=6) - 0.50)
        cracks = np.clip(1.0 - n_crack / 0.026, 0.0, 1.0)
        # Cast concrete horizontal formwork joints + recessed anchor tie-rod pockets
        form_y = np.exp(-((np.minimum((yy * 3.0) % 1.0, 1.0 - ((yy * 3.0) % 1.0)) * S * 0.333) / 3.8) ** 2)
        form_x = np.exp(-((np.minimum((xx * 2.0) % 1.0, 1.0 - ((xx * 2.0) % 1.0)) * S * 0.50) / 4.2) ** 2)
        form_j = np.maximum(form_y, form_x * 0.80)
        tie_holes = np.zeros((S, S), dtype=np.float32)
        for ty in (0.1667, 0.50, 0.8333):
            dy_t = (yy - ty) * S
            if np.min(np.abs(dy_t)) > 18.0:
                continue
            for ti in range(4):
                tx = (ti + 0.5) / 4.0
                dx_t = ((xx - tx + 0.5) % 1.0 - 0.5) * S
                tie_holes = np.maximum(tie_holes, np.exp(-(dx_t * dx_t + dy_t * dy_t) / 34.0))
        # Coastal salt efflorescence + emerald-olive damp basalt moss in fractures & formwork seams!
        moss = np.clip(((n_c2 - 0.50) * 2.6 + cracks * 0.45 + form_y * 0.38) * 0.65, 0.0, 0.74)
        salt_crust = np.clip((n_c1 - 0.60) * 3.4, 0.0, 1.0) * (1.0 - moss) * 0.34
        pock = np.clip((n_c3 - 0.66) * 3.5, 0.0, 1.0)
        block_var = (((np.floor(xx * 2.0).astype(np.int32) * 3 + np.floor(yy * 3.0).astype(np.int32) * 7) % 4).astype(np.float32) - 1.5) * 0.025

        h_pl = np.clip(
            0.54 + 0.22 * n_c1 + 0.16 * n_c2 - 0.48 * form_j - 0.46 * cracks - 0.42 * tie_holes - 0.24 * pock,
            0.02,
            0.98,
        )
        base_rock = np.clip(0.16 + 0.28 * n_c1 + 0.14 * (n_c2 - 0.5) + block_var - 0.14 * form_j - 0.12 * cracks - 0.13 * tie_holes + 0.22 * salt_crust, 0.03, 0.58)
        pl_r = np.clip(base_rock * 0.96 * (1.0 - moss) + 0.11 * moss + 0.04 * salt_crust, 0.03, 0.56)
        pl_g = np.clip(base_rock * 1.00 * (1.0 - moss) + 0.26 * moss + 0.04 * salt_crust, 0.03, 0.56)
        pl_b = np.clip(base_rock * 1.04 * (1.0 - moss) + 0.12 * moss + 0.03 * salt_crust, 0.03, 0.56)
        pl_orm = np.stack([
            np.clip(0.92 - 0.52 * form_j - 0.44 * cracks - 0.48 * tie_holes - 0.18 * (1.0 - n_c1), 0.22, 1.0),
            np.clip(0.74 + 0.18 * (1.0 - n_c1) + 0.12 * moss - 0.10 * salt_crust, 0.52, 0.96),
            np.full((S, S), 0.05, dtype=np.float32),
        ], axis=-1).astype(np.float32)
        self._specs["plinth"] = dict(
            albedo=np.stack([pl_r, pl_g, pl_b], axis=-1).astype(np.float32),
            normal=height_to_normal(h_pl, strength=24.0),
            orm=pl_orm,
        )

        # Print self-verifying PBR invariant stats for all 4 structural 1024px materials!
        min_std_map = {"titanium": 16.5, "gunmetal": 13.5, "bronze": 16.0, "plinth": 15.0}
        for k_mat in ("titanium", "gunmetal", "bronze", "plinth"):
            sp = self._specs[k_mat]
            alb_std = float(np.std(sp["albedo"] * 255.0))
            nz_min = float(np.min(sp["normal"][:, :, 2]) * 255.0)
            n_std = float(np.std(sp["normal"] * 255.0))
            h_m, w_m = sp["albedo"].shape[:2]
            print(f"    [PBR] {k_mat:10s} | {w_m}x{h_m} | alb_std={alb_std:5.1f} | norm_minZ={nz_min:5.1f} | norm_std={n_std:4.1f}")
            assert w_m == 1024 and h_m == 1024, f"{k_mat} must be 1024x1024"
            assert alb_std >= min_std_map[k_mat], f"{k_mat} albedo std {alb_std:.1f} < {min_std_map[k_mat]}!"
            assert nz_min <= 170.0, f"{k_mat} normal minZ {nz_min:.1f} too flat!"

        # -------------------------------------------------------------------
        # 5. Recessed Ithorian Cyan/Emerald-Gold Plasma Emitter Core (256x256, strictly bloom-safe!)
        # -------------------------------------------------------------------
        SE = 256
        ye, xe = np.mgrid[0:SE, 0:SE].astype(np.float32) / SE
        ve_up = 1.0 - ye
        turb_e = fbm(SE, SE, 23501, octaves=4)
        pulse_band = (0.5 + 0.5 * np.sin(ve_up * math.tau * 6.0)) ** 2
        fine_scan = (0.5 + 0.5 * np.sin(ve_up * math.tau * 32.0)) ** 3
        v_rib = (0.5 + 0.5 * np.cos(xe * math.tau * 4.0)) ** 6
        gold_node = (pulse_band * v_rib) * (0.55 + 0.45 * turb_e)

        # Strictly <= 0.72 sRGB & emissive_strength/boost <= 0.72 -> never triggers glow.rs bloom orbs!
        er = np.clip(0.16 + 0.20 * fine_scan + 0.40 * gold_node + 0.08 * turb_e, 0.08, 0.72)
        eg = np.clip(0.48 + 0.14 * pulse_band + 0.10 * fine_scan + 0.08 * gold_node, 0.28, 0.72)
        eb = np.clip(0.58 + 0.08 * pulse_band + 0.06 * turb_e - 0.14 * gold_node, 0.30, 0.72)
        em_alb = np.stack([er, eg, eb], axis=-1).astype(np.float32)
        self._specs["emitter_core"] = dict(
            albedo=em_alb,
            emissive_same_as_albedo=True,
            emissive_strength=0.68,
            roughness=0.22,
            metallic=0.05,
            extras={"uv_scroll": [0.0, -0.18], "pulse_hz": 0.55, "emissive_boost": 0.70},
        )

        # -------------------------------------------------------------------
        # 6. Sky-Piercing Volumetric Shield Ray Core (512x1024, BLEND, doubleSided)
        #    CRITICAL DX12 INVARIANTS:
        #      - ZERO vertical uv_scroll (uv_scroll[1] == 0.0) so repeat-wrapping NEVER
        #        pulls opaque base plasma onto the open upper rim!
        #      - Smooth cubic fade reaching EXACT alpha == 0.000 by v = 0.72 (top 28%
        #        completely invisible -> ZERO visible cylinder pipe rims from ANY angle!)
        # -------------------------------------------------------------------
        RH, RW = 1024, 512
        ry, rx = np.mgrid[0:RH, 0:RW].astype(np.float32)
        ru = rx / RW
        rv = 1.0 - (ry / RH)  # v=0 at pylon emitter crown, v=1 at mesh top!
        t_ray = fbm(RH, RW, 23601, octaves=4)
        fil_a = (0.5 + 0.5 * np.cos(ru * math.tau * 8.0 + t_ray * 1.4)) ** 3
        fil_b = (0.5 + 0.5 * np.cos(ru * math.tau * 16.0 - rv * math.tau * 4.0)) ** 4
        rise_ring = (0.5 + 0.5 * np.sin(rv * math.tau * 12.0)) ** 6

        # Smooth bottom entry + silky monotonic dissipation reaching exact alpha == 0.000 by rv = 0.72!
        # Gentle power curve avoids any sudden horizontal cutoff line while leaving top 28% 100% transparent!
        top_t = np.clip((0.72 - rv) / 0.64, 0.0, 1.0)
        top_env = (top_t * top_t * (3.0 - 2.0 * top_t)) ** 1.85
        bot_t = np.clip(rv / 0.045, 0.0, 1.0)
        bot_env = bot_t * bot_t * (3.0 - 2.0 * bot_t)
        env_v = bot_env * top_env
        base_flare = np.exp(-((rv / 0.14) ** 2)) * top_env

        intensity = np.clip(0.28 + 0.36 * fil_a + 0.24 * fil_b + 0.24 * rise_ring + 0.40 * base_flare, 0.0, 1.0)
        rc_r = np.clip(0.20 + 0.42 * base_flare + 0.20 * fil_b + 0.14 * rise_ring, 0.10, 0.72)
        rc_g = np.clip(0.54 + 0.12 * intensity + 0.06 * base_flare, 0.32, 0.72)
        rc_b = np.clip(0.62 + 0.08 * intensity - 0.12 * base_flare, 0.34, 0.72)
        rc_a = np.clip((0.12 + 0.24 * fil_a + 0.16 * fil_b + 0.14 * rise_ring + 0.26 * base_flare) * env_v, 0.0, 0.46)
        ray_core_rgba = np.stack([rc_r, rc_g, rc_b, rc_a], axis=-1).astype(np.float32)
        self._export_pack_tex("pr_tel_surf_shield_ray.png", ray_core_rgba)
        self._specs["ray_core"] = dict(
            albedo=ray_core_rgba,
            emissive_same_as_albedo=True,
            emissive_strength=0.72,
            roughness=0.16,
            metallic=0.0,
            alpha_mode="BLEND",
            double_sided=True,
            # Azimuthal spin ONLY (uv_scroll[1] == 0.0!) -> top fade stays 100% locked to Z!
            extras={"uv_scroll": [0.042, 0.0], "pulse_hz": 0.48, "emissive_boost": 0.74},
        )

        # -------------------------------------------------------------------
        # 7. Outer Atmospheric Containment Halo Sheath (512x1024, true-hex + scanlines, BLEND)
        #    Azimuthal spin ONLY + exact alpha == 0.000 by rv = 0.72!
        # -------------------------------------------------------------------
        hex_s = _true_hex_edge_dist(ru, rv, cols=10, rows=26)
        hex_line = np.clip(1.0 - hex_s / 0.16, 0.0, 1.0)
        scan_s = (0.5 + 0.5 * np.sin(rv * math.tau * 28.0)) ** 5
        t_sh = fbm(RH, RW, 23619, octaves=4)
        top_sh_t = np.clip((0.72 - rv) / 0.58, 0.0, 1.0)
        env_sh = bot_env * ((top_sh_t * top_sh_t * (3.0 - 2.0 * top_sh_t)) ** 1.65)

        rs_r = np.clip(0.12 + 0.22 * hex_line + 0.20 * scan_s + 0.16 * base_flare, 0.06, 0.70)
        rs_g = np.clip(0.52 + 0.14 * hex_line + 0.08 * scan_s, 0.30, 0.72)
        rs_b = np.clip(0.60 + 0.09 * hex_line + 0.06 * t_sh, 0.34, 0.72)
        rs_a = np.clip((0.032 + 0.18 * hex_line + 0.09 * scan_s + 0.04 * t_sh + 0.12 * base_flare) * env_sh, 0.0, 0.30)
        ray_sheath_rgba = np.stack([rs_r, rs_g, rs_b, rs_a], axis=-1).astype(np.float32)
        self._specs["ray_sheath"] = dict(
            albedo=ray_sheath_rgba,
            emissive_same_as_albedo=True,
            emissive_strength=0.68,
            roughness=0.16,
            metallic=0.0,
            alpha_mode="BLEND",
            double_sided=True,
            extras={"uv_scroll": [-0.032, 0.0], "pulse_hz": 0.32, "emissive_boost": 0.70},
        )

        # -------------------------------------------------------------------
        # 8. Crossed Volumetric Ray Vane (Silky Gaussian Edge Feather -> ZERO Hard Quad Edges!)
        #    ZERO uv_scroll so BOTH lateral u-fade AND top rv=0.72 fade stay 100% locked!
        # -------------------------------------------------------------------
        u_dist = np.abs(ru - 0.5) * 2.0
        edge_u = np.clip((1.0 - u_dist) / 0.44, 0.0, 1.0)
        edge_u = edge_u * edge_u * (3.0 - 2.0 * edge_u)
        core_u = np.exp(-((u_dist / 0.28) ** 2))
        halo_u = np.exp(-((u_dist / 0.64) ** 2))
        streak_v = 0.74 + 0.26 * np.sin((rv * 14.0 + t_ray * 1.1) * math.tau)
        rv_r = np.clip(0.24 + 0.40 * core_u + 0.16 * base_flare, 0.12, 0.72)
        rv_g = np.clip(0.54 + 0.12 * core_u + 0.06 * halo_u, 0.32, 0.72)
        rv_b = np.clip(0.62 + 0.08 * halo_u - 0.08 * core_u * base_flare, 0.36, 0.72)
        rv_a = np.clip((0.24 * core_u + 0.10 * halo_u) * streak_v * env_v * edge_u, 0.0, 0.32)
        ray_vane_rgba = np.stack([rv_r, rv_g, rv_b, rv_a], axis=-1).astype(np.float32)
        self._specs["ray_vane"] = dict(
            albedo=ray_vane_rgba,
            emissive_same_as_albedo=True,
            emissive_strength=0.70,
            roughness=0.14,
            metallic=0.0,
            alpha_mode="BLEND",
            double_sided=True,
            extras={"uv_scroll": [0.0, 0.0], "pulse_hz": 0.42, "emissive_boost": 0.72},
        )

        # -------------------------------------------------------------------
        # 8b. Soft Volumetric Harmonic Energy Collar Wave (ZERO Flat UFO Discs, ZERO Top/Bot Rim!)
        #     Azimuthal spin ONLY; exact alpha == 0.000 for rv <= 0.05 AND rv >= 0.72!
        # -------------------------------------------------------------------
        col_u = np.clip((rv - 0.06) / 0.64, 0.0, 1.0)
        col_env = (np.maximum(np.sin(col_u * math.pi), 0.0) ** 3.2) * (1.0 - 0.35 * col_u)
        col_hex = np.clip(1.0 - _true_hex_edge_dist(ru, rv, cols=12, rows=8) / 0.18, 0.0, 1.0)
        col_band = (0.5 + 0.5 * np.sin(rv * math.tau * 5.0)) ** 3
        cl_r = np.clip(0.20 + 0.28 * col_band + 0.16 * col_hex, 0.10, 0.70)
        cl_g = np.clip(0.54 + 0.12 * col_band + 0.08 * col_hex, 0.32, 0.72)
        cl_b = np.clip(0.62 + 0.08 * col_hex, 0.36, 0.72)
        cl_a = np.clip((0.04 + 0.10 * col_band + 0.08 * col_hex) * col_env, 0.0, 0.14)
        ray_collar_rgba = np.stack([cl_r, cl_g, cl_b, cl_a], axis=-1).astype(np.float32)
        self._specs["ray_collar"] = dict(
            albedo=ray_collar_rgba,
            emissive_same_as_albedo=True,
            emissive_strength=0.68,
            roughness=0.16,
            metallic=0.0,
            alpha_mode="BLEND",
            double_sided=True,
            extras={"uv_scroll": [0.048, 0.0], "pulse_hz": 0.40, "emissive_boost": 0.70},
        )

        # Verify zero-rim & bloom-safe invariants mathematically on EVERY ray & emitter material!
        for k_ray in ("ray_core", "ray_sheath", "ray_vane", "ray_collar"):
            sp = self._specs[k_ray]
            rgba = sp["albedo"]
            top_alpha_max = float(np.max(rgba[rv >= 0.72, 3]))
            rgb_max = float(np.max(rgba[:, :, :3]))
            uv_scr = sp["extras"]["uv_scroll"]
            assert uv_scr[1] == 0.0, f"{k_ray} must have uv_scroll[1]==0.0 (got {uv_scr})!"
            assert top_alpha_max == 0.0, f"{k_ray} top alpha (v>=0.72) must be 0.0, got {top_alpha_max:.4f}!"
            assert rgb_max <= 0.74, f"{k_ray} rgb_max {rgb_max:.3f} exceeds bloom-safe ceiling!"
            assert sp["emissive_strength"] <= 0.76 and sp["extras"]["emissive_boost"] <= 0.76
            print(f"    [RAY] {k_ray:10s} | top_a(v>=0.72)={top_alpha_max:.4f} | max_rgb={rgb_max:.3f} | uv_scroll={uv_scr}")
        em_sp = self._specs["emitter_core"]
        assert float(np.max(em_sp["albedo"])) <= 0.74 and em_sp["emissive_strength"] <= 0.72 and em_sp["extras"]["emissive_boost"] <= 0.72

        # -------------------------------------------------------------------
        # 9. Atmospheric Shield Containment Curtain TRUE Equilateral Hex Lattice (1024x1024, BLEND)
        #    ZERO uv_scroll so all 4 feathered edges stay 100% locked in live DX12!
        # -------------------------------------------------------------------
        # Curtain physical aspect is 98 m wide x 235 m tall -> H/W = 2.398.
        # For true equilateral hexagons: rows = round(cols * (H/W) / sqrt(3)) = round(20 * 2.398 / 1.732) = 28!
        CH = CW = 1024
        cy, cx = np.mgrid[0:CH, 0:CW].astype(np.float32)
        cu = cx / CW
        cv = 1.0 - (cy / CH)
        t_cur = fbm(CH, CW, 23701, octaves=4)
        hex_c = _true_hex_edge_dist(cu, cv, cols=20, rows=28)
        hex_sharp = np.clip(1.0 - hex_c / 0.11, 0.0, 1.0)
        hex_soft = np.clip(1.0 - hex_c / 0.34, 0.0, 1.0) * 0.28

        # Ascending harmonic energy scanlines & subtle vertical structural energy ribs
        scan_c = (0.5 + 0.5 * np.sin(cv * math.tau * 18.0 + np.sin(cu * math.tau * 3.0) * 0.20)) ** 6
        ribs_c = (0.5 + 0.5 * np.cos(cu * math.tau * 4.0)) ** 14
        # Smooth lateral, bottom & upper sky feathering so the barrier dissolves seamlessly on ALL 4 edges!
        lat_fade = np.clip(np.minimum(cu, 1.0 - cu) / 0.09, 0.0, 1.0)
        lat_fade = lat_fade * lat_fade * (3.0 - 2.0 * lat_fade)
        # Graceful arched upper fade reaching exact alpha == 0.000 cleanly below top edge!
        arch_top = 0.88 - 0.10 * ((cu - 0.5) * 2.0) ** 2
        top_fade = np.clip((arch_top - cv) / 0.42, 0.0, 1.0) ** 1.75
        # Smooth cubic Hermite bottom feather over bottom 6% -> ZERO bright bottom bar artifact!
        bf_t = np.clip((cv - 0.006) / 0.058, 0.0, 1.0)
        bot_fade = bf_t * bf_t * (3.0 - 2.0 * bf_t)
        bot_warmth = np.exp(-(((cv - 0.10) / 0.085) ** 2))

        cur_energy = np.clip(hex_sharp * 0.88 + hex_soft + scan_c * 0.55 + ribs_c * 0.42 + bot_warmth * 0.32, 0.0, 1.0)
        ch_r = np.clip(0.12 + 0.24 * hex_sharp + 0.30 * scan_c + 0.18 * bot_warmth + 0.16 * ribs_c, 0.06, 0.72)
        ch_g = np.clip(0.52 + 0.16 * cur_energy, 0.30, 0.72)
        ch_b = np.clip(0.60 + 0.10 * cur_energy - 0.10 * scan_c, 0.34, 0.72)
        # Crystal-clear interior cells (~0.028) + razor-crisp glowing equilateral hex edges (~0.32)
        ch_a = np.clip(
            (0.028 + 0.25 * hex_sharp + 0.044 * hex_soft + 0.12 * scan_c + 0.09 * ribs_c + 0.08 * bot_warmth + 0.022 * t_cur)
            * lat_fade * top_fade * bot_fade,
            0.0,
            0.40,
        )
        cur_hex_rgba = np.stack([ch_r, ch_g, ch_b, ch_a], axis=-1).astype(np.float32)
        self._export_pack_tex("pr_tel_surf_shield_curtain.png", cur_hex_rgba)
        self._specs["curtain_hex"] = dict(
            albedo=cur_hex_rgba,
            emissive_same_as_albedo=True,
            emissive_strength=0.72,
            roughness=0.16,
            metallic=0.0,
            alpha_mode="BLEND",
            double_sided=True,
            extras={"uv_scroll": [0.0, 0.0], "pulse_hz": 0.30, "emissive_boost": 0.72},
        )

        # -------------------------------------------------------------------
        # 10. Secondary Counter-Drifting Golden-Emerald Harmonic Veil (512x512)
        # -------------------------------------------------------------------
        S5 = 512
        y5, x5 = np.mgrid[0:S5, 0:S5].astype(np.float32) / S5
        v5 = 1.0 - y5
        t5 = fbm(S5, S5, 23777, octaves=4)
        diag_wave = (0.5 + 0.5 * np.sin((x5 * 3.0 + v5 * 5.0 + t5 * 0.4) * math.tau)) ** 4
        lat5 = np.clip(np.minimum(x5, 1.0 - x5) / 0.12, 0.0, 1.0)
        lat5 = lat5 * lat5 * (3.0 - 2.0 * lat5)
        arch5 = 0.86 - 0.10 * ((x5 - 0.5) * 2.0) ** 2
        top5 = np.clip((arch5 - v5) / 0.46, 0.0, 1.0) ** 1.85
        b5_t = np.clip((v5 - 0.008) / 0.065, 0.0, 1.0)
        bot5 = b5_t * b5_t * (3.0 - 2.0 * b5_t)
        sh_r = np.clip(0.32 + 0.34 * diag_wave, 0.14, 0.72)
        sh_g = np.clip(0.56 + 0.12 * diag_wave, 0.34, 0.72)
        sh_b = np.clip(0.48 + 0.12 * t5, 0.28, 0.70)
        sh_a = np.clip((0.018 + 0.12 * diag_wave * (0.5 + 0.5 * t5)) * lat5 * top5 * bot5, 0.0, 0.18)
        cur_sh_rgba = np.stack([sh_r, sh_g, sh_b, sh_a], axis=-1).astype(np.float32)
        self._specs["curtain_shimmer"] = dict(
            albedo=cur_sh_rgba,
            emissive_same_as_albedo=True,
            emissive_strength=0.68,
            roughness=0.16,
            metallic=0.0,
            alpha_mode="BLEND",
            double_sided=True,
            extras={"uv_scroll": [0.0, 0.0], "pulse_hz": 0.48, "emissive_boost": 0.70},
        )

        # -------------------------------------------------------------------
        # 11. Exterior Chaos Waste Scorched Obsidian & Rust-Red Dust Badlands (1024x1024)
        #     ZERO vegetation! Orbitally annihilated dead basalt slag + iron-oxide red dust!
        # -------------------------------------------------------------------
        nc_a = fbm(S, S, 23801, octaves=6)
        nc_b = fbm(S, S, 23813, octaves=7)
        nc_strata = np.sin((yy * 7.0 + nc_a * 2.2) * math.tau) * 0.5 + 0.5
        nc_crack = np.abs(fbm(S, S, 23827, octaves=6) - 0.50)
        cracks_cw = np.clip(1.0 - nc_crack / 0.025, 0.0, 1.0)
        # Wind-blown Martian/Telosian rust-red iron-oxide dust pooling in crater valleys & ledges
        red_dust = np.clip((nc_a - 0.34) * 2.4 + (1.0 - nc_strata) * 0.32, 0.0, 1.0) * (1.0 - cracks_cw * 0.7)
        char_ridge = np.clip((nc_b - 0.52) * 3.0, 0.0, 1.0)

        h_cw = np.clip(
            0.52 + 0.24 * nc_a + 0.16 * nc_b + 0.10 * nc_strata - 0.48 * cracks_cw - 0.08 * red_dust,
            0.02,
            0.98,
        )
        # Dark scorched obsidian rock (`0.09..0.24`) contrasted sharply against dead rust-red dust (`0.48, 0.21, 0.12`)
        cw_obs = np.clip(0.11 + 0.14 * nc_b + 0.08 * nc_strata - 0.09 * cracks_cw - 0.04 * char_ridge, 0.03, 0.34)
        cw_r = np.clip(cw_obs * 1.15 * (1.0 - red_dust * 0.85) + (0.44 + 0.18 * nc_b) * (red_dust * 0.85), 0.04, 0.66)
        cw_g = np.clip(cw_obs * 0.96 * (1.0 - red_dust * 0.85) + (0.18 + 0.09 * nc_b) * (red_dust * 0.85), 0.03, 0.36)
        cw_b = np.clip(cw_obs * 0.92 * (1.0 - red_dust * 0.85) + (0.11 + 0.05 * nc_a) * (red_dust * 0.85), 0.02, 0.28)
        cw_orm = np.stack([
            np.clip(0.94 - 0.52 * cracks_cw - 0.20 * (1.0 - nc_a), 0.22, 1.0),
            np.clip(0.76 + 0.18 * red_dust - 0.24 * char_ridge, 0.42, 0.96),
            np.clip(0.06 + 0.12 * char_ridge * (1.0 - red_dust), 0.02, 0.24),
        ], axis=-1).astype(np.float32)
        self._specs["chaos_slag"] = dict(
            albedo=np.stack([cw_r, cw_g, cw_b], axis=-1).astype(np.float32),
            normal=height_to_normal(h_cw, strength=22.0),
            orm=cw_orm,
        )

        # -------------------------------------------------------------------
        # 12. Toxic Sulfuric Yellow-Amber Acid Basin Crust (512x512, bloom-safe <= 0.72)
        #     Dark vitrified slag crust around glowing murky yellow-sulfur acid fissures
        #     (unmistakably toxic sulfuric acid, NEVER green grass/moss!)
        # -------------------------------------------------------------------
        S5 = 512
        ya, xa = np.mgrid[0:S5, 0:S5].astype(np.float32) / S5
        na1 = fbm(S5, S5, 23901, octaves=5)
        na2 = fbm(S5, S5, 23911, octaves=6)
        acid_vein = np.clip(1.0 - np.abs(na2 - 0.50) / 0.080, 0.0, 1.0)
        acid_pool = np.clip((na1 - 0.34) * 2.4, 0.0, 1.0)
        h_ac = np.clip(0.48 + 0.16 * na1 + 0.12 * na2 - 0.28 * acid_vein, 0.04, 0.96)
        # Dark charred mineral crust + murky toxic yellow-amber-chartreuse sulfur pools
        ac_r = np.clip(0.11 + 0.44 * acid_pool + 0.18 * acid_vein, 0.05, 0.70)
        ac_g = np.clip(0.11 + 0.40 * acid_pool + 0.18 * acid_vein, 0.05, 0.68)
        ac_b = np.clip(0.04 + 0.05 * acid_pool + 0.03 * na2, 0.02, 0.14)
        ac_orm = np.stack([
            np.clip(0.92 - 0.28 * (1.0 - acid_pool), 0.45, 1.0),
            np.clip(0.20 + 0.48 * (1.0 - acid_pool), 0.14, 0.80),
            np.full((S5, S5), 0.04, dtype=np.float32),
        ], axis=-1).astype(np.float32)
        self._specs["chaos_acid"] = dict(
            albedo=np.stack([ac_r, ac_g, ac_b], axis=-1).astype(np.float32),
            normal=height_to_normal(h_ac, strength=12.0),
            orm=ac_orm,
            emissive_same_as_albedo=True,
            emissive_strength=0.58,
            extras={"uv_scroll": [0.008, 0.005], "pulse_hz": 0.28, "emissive_boost": 0.60},
        )
        cw_std = float(np.std(self._specs["chaos_slag"]["albedo"] * 255.0))
        cw_nz = float(np.min(self._specs["chaos_slag"]["normal"][:, :, 2]) * 255.0)
        print(f"    [PBR] chaos_slag | 1024x1024 | alb_std={cw_std:5.1f} | norm_minZ={cw_nz:5.1f}")
        assert cw_std >= 18.0 and cw_nz <= 165.0, f"chaos_slag stats out of spec: std={cw_std}, minZ={cw_nz}"


# ---------------------------------------------------------------------------
# Clean-Room Watertight Architectural BMesh Builders (0 Inverted UVs, 0 Degenerate Tris!)
# ---------------------------------------------------------------------------

def _merge_sub(dst: bmesh.types.BMesh, src: bmesh.types.BMesh) -> None:
    if len(src.faces) == 0:
        src.free()
        return
    tmp = bpy.data.meshes.new("_tmp_shield_merge")
    src.to_mesh(tmp)
    src.free()
    dst.from_mesh(tmp)
    bpy.data.meshes.remove(tmp)


def _clean_degen_and_verify(bm: bmesh.types.BMesh, min_area: float = 1e-6) -> None:
    """Removes any microscopic bevel/triangulation sliver triangles so meshscope reports 0 degenerate tris."""
    bmesh.ops.dissolve_degenerate(bm, dist=1e-4, edges=bm.edges)
    bmesh.ops.triangulate(bm, faces=bm.faces)
    bad = [f for f in bm.faces if f.calc_area() < min_area]
    if bad:
        bmesh.ops.delete(bm, geom=bad, context="FACES")


def _finalize_obj(
    name: str,
    bm: bmesh.types.BMesh,
    mat: bpy.types.Material,
    smooth: bool = False,
    recalc_normals: bool = True,
) -> bpy.types.Object | None:
    if len(bm.faces) == 0:
        bm.free()
        return None
    if recalc_normals and len(bm.faces) > 2:
        bmesh.ops.recalc_face_normals(bm, faces=bm.faces)
    _clean_degen_and_verify(bm)
    ensure_positive_uvs(bm)
    mesh = bpy.data.meshes.new(name)
    bm.to_mesh(mesh)
    bm.free()
    if smooth:
        mesh.polygons.foreach_set("use_smooth", [True] * len(mesh.polygons))
    mesh.materials.append(mat)
    obj = bpy.data.objects.new(name, mesh)
    bpy.context.scene.collection.objects.link(obj)
    return obj


def _add_chamfered_box(
    bm: bmesh.types.BMesh,
    center: tuple[float, float, float],
    size: tuple[float, float, float],
    rot_xyz: tuple[float, float, float] = (0.0, 0.0, 0.0),
    bevel: float = 0.06,
    uv_scale: float = 0.22,
) -> None:
    sub = bmesh.new()
    bmesh.ops.create_cube(sub, size=1.0)
    sx, sy, sz = size
    for v in sub.verts:
        v.co = Vector((v.co.x * sx, v.co.y * sy, v.co.z * sz))
    b = min(bevel, min(sx, sy, sz) * 0.20)
    if b > 0.012:
        bmesh.ops.bevel(
            sub,
            geom=list(sub.edges),
            offset=b,
            segments=1,
            profile=0.5,
            affect="EDGES",
            clamp_overlap=True,
        )
    m = Matrix.Translation(Vector(center)) @ Euler(rot_xyz, "XYZ").to_matrix().to_4x4()
    bmesh.ops.transform(sub, matrix=m, verts=sub.verts)
    bmesh.ops.recalc_face_normals(sub, faces=sub.faces)
    auto_box_uv(sub, scale=uv_scale)
    _merge_sub(bm, sub)


def _add_tapered_prism_z(
    bm: bmesh.types.BMesh,
    n_sides: int,
    z0: float,
    z1: float,
    r0: float,
    r1: float,
    rot_offset_rad: float = 0.0,
    uv_scale: float = 0.14,
    cap_bot: bool = True,
    cap_top: bool = True,
) -> None:
    sub = bmesh.new()
    bot = []
    top = []
    for k in range(n_sides):
        ang = rot_offset_rad + (k / n_sides) * math.tau
        ca, sa = math.cos(ang), math.sin(ang)
        bot.append(sub.verts.new((ca * r0, sa * r0, z0)))
        top.append(sub.verts.new((ca * r1, sa * r1, z1)))
    for k in range(n_sides):
        kn = (k + 1) % n_sides
        sub.faces.new((bot[k], bot[kn], top[kn], top[k]))
    if cap_bot:
        sub.faces.new(list(reversed(bot)))
    if cap_top:
        sub.faces.new(top)
    bmesh.ops.recalc_face_normals(sub, faces=sub.faces)
    auto_box_uv(sub, scale=uv_scale)
    _merge_sub(bm, sub)


def _add_lathe_ring(
    bm: bmesh.types.BMesh,
    profile_rz: list[tuple[float, float]],
    segs: int = 32,
    rot_offset_rad: float = 0.0,
    uv_scale: float = 0.18,
    cylindrical_uv: bool = False,
    u_tiles: float = 8.0,
) -> None:
    """Closed watertight ring revolved around +Z from a closed CCW (r, z) polygon (zero degenerate seam tris)."""
    sub = bmesh.new()
    n_p = len(profile_rz)
    rings: list[list[bmesh.types.BMVert]] = []
    for r, z in profile_rz:
        ring = []
        for si in range(segs):
            ang = rot_offset_rad + (si / segs) * math.tau
            ring.append(sub.verts.new((math.cos(ang) * r, math.sin(ang) * r, z)))
        rings.append(ring)
    for pi in range(n_p):
        r0 = rings[pi]
        r1 = rings[(pi + 1) % n_p]
        for si in range(segs):
            sn = (si + 1) % segs
            try:
                sub.faces.new((r0[si], r0[sn], r1[sn], r1[si]))
            except ValueError:
                pass
    bmesh.ops.recalc_face_normals(sub, faces=sub.faces)
    if cylindrical_uv:
        uv_layer = sub.loops.layers.uv.verify()
        # Cumulative arc-length along profile so horizontal caps NEVER get zero-area degenerate UVs!
        v_prof = [0.0]
        for pi in range(n_p):
            r0, z0 = profile_rz[pi]
            r1, z1 = profile_rz[(pi + 1) % n_p]
            v_prof.append(v_prof[-1] + max(math.hypot(r1 - r0, z1 - z0), 1e-3))
        for pi in range(n_p):
            v0 = v_prof[pi] * uv_scale
            v1 = v_prof[pi + 1] * uv_scale
            r0 = rings[pi]
            r1 = rings[(pi + 1) % n_p]
            for si in range(segs):
                sn = (si + 1) % segs
                u0 = (si / segs) * u_tiles
                u1 = ((si + 1) / segs) * u_tiles
                f = sub.faces.get((r0[si], r0[sn], r1[sn], r1[si]))
                if f is None:
                    f = sub.faces.get((r1[si], r1[sn], r0[sn], r0[si]))
                if f is not None:
                    for lp in f.loops:
                        if lp.vert == r0[si]:
                            lp[uv_layer].uv = (u0, v0)
                        elif lp.vert == r0[sn]:
                            lp[uv_layer].uv = (u1, v0)
                        elif lp.vert == r1[sn]:
                            lp[uv_layer].uv = (u1, v1)
                        else:
                            lp[uv_layer].uv = (u0, v1)
        ensure_positive_uvs(sub)
    else:
        auto_box_uv(sub, scale=uv_scale)
    _merge_sub(bm, sub)


def _add_swept_quad_beam(
    bm: bmesh.types.BMesh,
    sections: list[tuple[Vector, Vector, Vector, float, float]],
    uv_scale: float = 0.16,
) -> None:
    """Sweeps a chamfered octagonal architectural strut along `sections = [(center, right, fwd, hw, hd), ...]`."""
    sub = bmesh.new()
    rings: list[list[bmesh.types.BMVert]] = []
    for ctr, right, fwd, hw, hd in sections:
        cw = hw * 0.24
        cd = hd * 0.24
        pts = [
            (-hw + cw, -hd),
            (+hw - cw, -hd),
            (+hw, -hd + cd),
            (+hw, +hd - cd),
            (+hw - cw, +hd),
            (-hw + cw, +hd),
            (-hw, +hd - cd),
            (-hw, -hd + cd),
        ]
        ring = [sub.verts.new(ctr + right * px + fwd * py) for px, py in pts]
        rings.append(ring)
    n_c = len(rings[0])
    for si in range(len(rings) - 1):
        r0, r1 = rings[si], rings[si + 1]
        for k in range(n_c):
            kn = (k + 1) % n_c
            sub.faces.new((r0[k], r0[kn], r1[kn], r1[k]))
    sub.faces.new(list(reversed(rings[0])))
    sub.faces.new(rings[-1])
    bmesh.ops.recalc_face_normals(sub, faces=sub.faces)
    auto_box_uv(sub, scale=uv_scale)
    _merge_sub(bm, sub)


def _add_strut_between(
    bm: bmesh.types.BMesh,
    p0: tuple[float, float, float],
    p1: tuple[float, float, float],
    r0: float,
    r1: float,
    segs: int = 8,
    uv_scale: float = 0.28,
) -> None:
    sub = bmesh.new()
    a, b = Vector(p0), Vector(p1)
    d = b - a
    if d.length < 1e-4:
        sub.free()
        return
    z_ax = d.normalized()
    ref = Vector((1.0, 0.0, 0.0)) if abs(z_ax.x) < 0.85 else Vector((0.0, 1.0, 0.0))
    x_ax = z_ax.cross(ref).normalized()
    y_ax = z_ax.cross(x_ax).normalized()
    ring0 = []
    ring1 = []
    for k in range(segs):
        ang = (k / segs) * math.tau
        ca, sa = math.cos(ang), math.sin(ang)
        ring0.append(sub.verts.new(a + (x_ax * ca + y_ax * sa) * r0))
        ring1.append(sub.verts.new(b + (x_ax * ca + y_ax * sa) * r1))
    for k in range(segs):
        kn = (k + 1) % segs
        sub.faces.new((ring0[k], ring0[kn], ring1[kn], ring1[k]))
    sub.faces.new(list(reversed(ring0)))
    sub.faces.new(ring1)
    bmesh.ops.recalc_face_normals(sub, faces=sub.faces)
    auto_box_uv(sub, scale=uv_scale)
    _merge_sub(bm, sub)


def _add_open_flared_cone(
    bm: bmesh.types.BMesh,
    z0: float,
    z1: float,
    r0: float,
    r1: float,
    segs: int = 24,
    v_rings: int = 12,
    u_tiles: float = 2.0,
    tilt_matrix: Matrix | None = None,
    twist_rad: float = 0.0,
    flare_pow: float = 1.15,
) -> None:
    """Smooth open flared energy cone/cylinder with positive upright UVs (v=0 at z0 -> v=1 at z1)."""
    uv_layer = bm.loops.layers.uv.verify()
    grid: list[list[bmesh.types.BMVert]] = []
    for ri in range(v_rings + 1):
        tv = ri / v_rings
        z = z0 + (z1 - z0) * tv
        r = r0 + (r1 - r0) * (tv ** flare_pow)
        tw = twist_rad * tv
        ring = []
        for si in range(segs + 1):
            ang = (si / segs) * math.tau + tw
            p = Vector((math.cos(ang) * r, math.sin(ang) * r, z))
            if tilt_matrix is not None:
                p = tilt_matrix @ p
            ring.append(bm.verts.new(p))
        grid.append(ring)
    for ri in range(v_rings):
        v0, v1 = ri / v_rings, (ri + 1) / v_rings
        for si in range(segs):
            u0 = (si / segs) * u_tiles
            u1 = ((si + 1) / segs) * u_tiles
            f = bm.faces.new((grid[ri][si], grid[ri][si + 1], grid[ri + 1][si + 1], grid[ri + 1][si]))
            for lp, uv in zip(f.loops, ((u0, v0), (u1, v0), (u1, v1), (u0, v1))):
                lp[uv_layer].uv = uv


def _add_volumetric_bell_collar(
    bm: bmesh.types.BMesh,
    z0: float,
    z1: float,
    r0: float,
    r1: float,
    belly_bulge: float = 3.5,
    segs: int = 32,
    v_rings: int = 8,
    u_tiles: float = 3.0,
) -> None:
    """Tall steeply-flared volumetric atmospheric harmonic wave collar hugging the rising beam (ZERO flat discs!)."""
    uv_layer = bm.loops.layers.uv.verify()
    grid: list[list[bmesh.types.BMVert]] = []
    for ri in range(v_rings + 1):
        tv = ri / v_rings
        z = z0 + (z1 - z0) * tv
        # Smooth organic bell-curve swell that tapers seamlessly back toward the column at top & bottom
        r = r0 + (r1 - r0) * tv + belly_bulge * (math.sin(tv * math.pi) ** 1.35)
        ring = []
        for si in range(segs + 1):
            ang = (si / segs) * math.tau
            ring.append(bm.verts.new((math.cos(ang) * r, math.sin(ang) * r, z)))
        grid.append(ring)
    for ri in range(v_rings):
        v0, v1 = ri / v_rings, (ri + 1) / v_rings
        for si in range(segs):
            u0 = (si / segs) * u_tiles
            u1 = ((si + 1) / segs) * u_tiles
            f = bm.faces.new((grid[ri][si], grid[ri][si + 1], grid[ri + 1][si + 1], grid[ri + 1][si]))
            for lp, uv in zip(f.loops, ((u0, v0), (u1, v0), (u1, v1), (u0, v1))):
                lp[uv_layer].uv = uv


def _add_curved_3d_canopy_filament(
    bm: bmesh.types.BMesh,
    az0_rad: float,
    z0: float,
    z1: float,
    r_start: float,
    r_end: float,
    tube_r0: float,
    tube_r1: float,
    twist_rad: float = 0.45,
    segs: int = 12,
    v_rings: int = 14,
) -> None:
    """Graceful 3D curving ionospheric energy flux filament fanning outward & spiraling gently into the sky."""
    uv_layer = bm.loops.layers.uv.verify()
    centers: list[Vector] = []
    radii: list[float] = []
    for ri in range(v_rings + 1):
        tv = ri / v_rings
        z = z0 + (z1 - z0) * tv
        # Sweeps smoothly outward with natural magnetic flux-line curvature (starts tight, fans aloft!)
        rad_xy = r_start + (r_end - r_start) * (tv ** 1.48)
        az = az0_rad + twist_rad * (tv ** 1.25)
        centers.append(Vector((math.cos(az) * rad_xy, math.sin(az) * rad_xy, z)))
        radii.append(tube_r0 + (tube_r1 - tube_r0) * (tv ** 1.15))

    grid: list[list[bmesh.types.BMVert]] = []
    for ri in range(v_rings + 1):
        if ri == 0:
            tang = (centers[1] - centers[0]).normalized()
        elif ri == v_rings:
            tang = (centers[ri] - centers[ri - 1]).normalized()
        else:
            tang = (centers[ri + 1] - centers[ri - 1]).normalized()
        ref = Vector((1.0, 0.0, 0.0)) if abs(tang.x) < 0.85 else Vector((0.0, 1.0, 0.0))
        bx = tang.cross(ref).normalized()
        by = tang.cross(bx).normalized()
        ctr = centers[ri]
        tr = radii[ri]
        ring = []
        for si in range(segs + 1):
            ang = (si / segs) * math.tau
            p = ctr + (bx * math.cos(ang) + by * math.sin(ang)) * tr
            ring.append(bm.verts.new(p))
        grid.append(ring)

    for ri in range(v_rings):
        v0, v1 = ri / v_rings, (ri + 1) / v_rings
        for si in range(segs):
            u0 = si / segs
            u1 = (si + 1) / segs
            f = bm.faces.new((grid[ri][si], grid[ri][si + 1], grid[ri + 1][si + 1], grid[ri + 1][si]))
            for lp, uv in zip(f.loops, ((u0, v0), (u1, v0), (u1, v1), (u0, v1))):
                lp[uv_layer].uv = uv


def _add_ray_vane_ribbon(
    bm: bmesh.types.BMesh,
    z0: float,
    z1: float,
    w0: float,
    w1: float,
    yaw_rad: float,
    v_rings: int = 12,
) -> None:
    """Volumetric flared light-ray ribbon rotated around Z by `yaw_rad` with upright [0..1] UVs."""
    uv_layer = bm.loops.layers.uv.verify()
    ca, sa = math.cos(yaw_rad), math.sin(yaw_rad)
    rows: list[tuple[bmesh.types.BMVert, bmesh.types.BMVert]] = []
    for ri in range(v_rings + 1):
        tv = ri / v_rings
        z = z0 + (z1 - z0) * tv
        hw = 0.5 * (w0 + (w1 - w0) * (tv ** 1.15))
        rows.append((
            bm.verts.new((-hw * ca, -hw * sa, z)),
            bm.verts.new((+hw * ca, +hw * sa, z)),
        ))
    for ri in range(v_rings):
        v0, v1 = ri / v_rings, (ri + 1) / v_rings
        a0, b0 = rows[ri]
        a1, b1 = rows[ri + 1]
        f = bm.faces.new((a0, b0, b1, a1))
        for lp, uv in zip(f.loops, ((0.0, v0), (1.0, v0), (1.0, v1), (0.0, v1))):
            lp[uv_layer].uv = uv


def _add_recessed_louver_bay(
    bm_tit: bmesh.types.BMesh,
    bm_gun: bmesh.types.BMesh,
    bm_brz: bmesh.types.BMesh,
    bm_emit: bmesh.types.BMesh,
    angle_rad: float,
    radius_face: float,
    z0: float,
    z1: float,
    width: float,
    n_louvers: int,
) -> None:
    """Deeply recessed Star Wars louvered atmospheric plasma emitter bay mounted flush on a tower face."""
    ca, sa = math.cos(angle_rad), math.sin(angle_rad)
    out = Vector((ca, sa, 0.0))
    tang = Vector((-sa, ca, 0.0))
    z_mid = 0.5 * (z0 + z1)
    h = z1 - z0
    rot_z = (0.0, 0.0, angle_rad)

    # Recessed glowing emitter plasma core behind the dark gunmetal louvers
    c_emit = out * (radius_face + 0.08) + Vector((0.0, 0.0, z_mid))
    _add_chamfered_box(bm_emit, tuple(c_emit), (0.16, width * 0.64, h * 0.90), rot_xyz=rot_z, bevel=0.02, uv_scale=0.32)

    # Left & right beveled titanium-durasteel architectural side jambs
    jamb_w = width * 0.22
    for sgn in (-1.0, 1.0):
        cj = out * (radius_face + 0.22) + tang * (sgn * (width * 0.42)) + Vector((0.0, 0.0, z_mid))
        _add_chamfered_box(bm_tit, tuple(cj), (0.54, jamb_w, h + 0.42), rot_xyz=rot_z, bevel=0.05, uv_scale=0.16)
        cb = out * (radius_face + 0.38) + tang * (sgn * (width * 0.43)) + Vector((0.0, 0.0, z_mid))
        _add_chamfered_box(bm_brz, tuple(cb), (0.30, jamb_w * 1.12, 0.42), rot_xyz=rot_z, bevel=0.04, uv_scale=0.28)

    # Top & bottom cantilevered dark-gunmetal brow & sill hoods
    for z_end in (z0 - 0.16, z1 + 0.16):
        ch = out * (radius_face + 0.26) + Vector((0.0, 0.0, z_end))
        _add_chamfered_box(bm_gun, tuple(ch), (0.64, width * 1.08, 0.38), rot_xyz=rot_z, bevel=0.05, uv_scale=0.20)

    # Downward-angled Star Wars baffle louver slats spanning across the recessed plasma slit
    slat_pitch = (h * 0.88) / max(n_louvers + 1, 2)
    tilt_m = Matrix.Rotation(angle_rad, 3, "Z") @ Matrix.Rotation(math.radians(24.0), 3, "Y")
    slat_euler = tuple(tilt_m.to_euler("XYZ"))
    for k in range(1, n_louvers + 1):
        zk = z0 + h * 0.06 + k * slat_pitch
        cs = out * (radius_face + 0.34) + Vector((0.0, 0.0, zk))
        _add_chamfered_box(bm_gun, tuple(cs), (0.34, width * 0.68, 0.12), rot_xyz=slat_euler, bevel=0.02, uv_scale=0.35)


# ---------------------------------------------------------------------------
# 1. Colossal Ithorian Atmospheric Restoration Shield Pylon (`16.8 x 16.8 x 62.0 m`)
# ---------------------------------------------------------------------------

def build_shield_pylon(cache: ShieldMaterialCache) -> list[bpy.types.Object]:
    bm_tit = bmesh.new()
    bm_gun = bmesh.new()
    bm_brz = bmesh.new()
    bm_pln = bmesh.new()
    bm_emit = bmesh.new()
    bm_fld = bmesh.new()

    oct_off = math.radians(22.5)  # Flat N/S/E/W + 45-deg faces!

    # =========================================================================
    # A. MONUMENTAL WIDE STEPPED BASALT-ANCHORED PLINTH & HUMAN-SCALE BLAST DOORS
    # =========================================================================
    # Broad pyramidally anchored octagonal mega-base (`R = 7.45 m -> 6.65 m`, `Z = 0..2.1 m`)
    _add_tapered_prism_z(bm_pln, 8, 0.0, 2.10, 7.45, 6.65, rot_offset_rad=oct_off, uv_scale=0.12)
    _add_tapered_prism_z(bm_gun, 8, 2.00, 4.40, 5.85, 4.85, rot_offset_rad=oct_off, uv_scale=0.14)
    _add_lathe_ring(
        bm_brz,
        [(4.60, 4.15), (5.05, 4.15), (5.14, 4.35), (4.98, 4.56), (4.56, 4.56)],
        segs=16,
        rot_offset_rad=oct_off,
        uv_scale=0.22,
    )

    # 8 colossal foundation corner anchor piers gripping the outer plinth
    for k in range(8):
        ang = oct_off + k * (math.tau / 8.0)
        ca, sa = math.cos(ang), math.sin(ang)
        _add_chamfered_box(bm_gun, (ca * 6.85, sa * 6.85, 1.15), (1.35, 1.05, 2.30), rot_xyz=(0.0, 0.0, ang), bevel=0.09, uv_scale=0.18)
        _add_chamfered_box(bm_brz, (ca * 7.38, sa * 7.38, 0.80), (0.42, 0.56, 1.20), rot_xyz=(0.0, 0.0, ang), bevel=0.05, uv_scale=0.28)

    # 4 cardinal human-scale armored maintenance bunker portals at base (Z=0.4..3.8 m -> unmistakable scale!)
    for k in range(4):
        ang = k * (math.tau / 4.0)
        ca, sa = math.cos(ang), math.sin(ang)
        _add_chamfered_box(bm_tit, (ca * 5.45, sa * 5.45, 2.30), (1.15, 2.75, 3.40), rot_xyz=(0.0, 0.0, ang), bevel=0.09, uv_scale=0.20)
        _add_chamfered_box(bm_gun, (ca * 5.95, sa * 5.95, 2.08), (0.34, 1.85, 2.65), rot_xyz=(0.0, 0.0, ang), bevel=0.04, uv_scale=0.28)
        _add_chamfered_box(bm_brz, (ca * 6.12, sa * 6.12, 3.68), (0.85, 2.45, 0.28), rot_xyz=(0.0, 0.0, ang), bevel=0.04, uv_scale=0.28)
        _add_chamfered_box(bm_emit, (ca * 6.16, sa * 6.16, 3.48), (0.14, 1.35, 0.16), rot_xyz=(0.0, 0.0, ang), bevel=0.02, uv_scale=0.55)

    # =========================================================================
    # B. 4 COLOSSAL WIDE-STANCE SWEEPING FLYING BUTTRESS PIERS (Z = 0 .. 28.5 m)
    # =========================================================================
    for k in range(4):
        ang = math.radians(45.0 + k * 90.0)
        ca, sa = math.cos(ang), math.sin(ang)
        out = Vector((ca, sa, 0.0))
        tang = Vector((-sa, ca, 0.0))

        # Bold pyramidal sweep from R=7.85 m at ground to R=2.70 m at Z=28.5 m (monumental grounded stance!)
        butt_stations = [
            (0.00, 7.85, 0.96, 1.35),
            (5.40, 6.75, 0.86, 1.18),
            (12.80, 5.30, 0.74, 1.00),
            (20.50, 3.90, 0.62, 0.82),
            (28.20, 2.65, 0.48, 0.62),
        ]
        secs = [(out * r + Vector((0.0, 0.0, z)), tang, out, hw, hd) for z, r, hw, hd in butt_stations]
        _add_swept_quad_beam(bm_tit, secs, uv_scale=0.12)

        # Dark anodized gunmetal inner structural keel web bracing buttress to core
        keel_stations = [
            (0.80, 6.05, 0.50, 1.45),
            (11.00, 4.35, 0.42, 1.08),
            (24.00, 2.75, 0.34, 0.72),
        ]
        k_secs = [(out * r + Vector((0.0, 0.0, z)), tang, out, hw, hd) for z, r, hw, hd in keel_stations]
        _add_swept_quad_beam(bm_gun, k_secs, uv_scale=0.16)

        # Heavy stepped champagne-bronze buttress clamp collars & twin diagonal hydraulic tension struts!
        for z_c, r_c, w_c in ((6.8, 6.45, 2.10), (15.5, 4.82, 1.72)):
            cp = out * r_c + Vector((0.0, 0.0, z_c))
            _add_chamfered_box(bm_brz, tuple(cp), (2.30, w_c, 0.72), rot_xyz=(0.0, 0.0, ang), bevel=0.07, uv_scale=0.22)
        for sgn in (-0.50, +0.50):
            p_lo = tuple(out * 6.05 + tang * sgn + Vector((0.0, 0.0, 9.8)))
            p_hi = tuple(out * 2.90 + tang * sgn + Vector((0.0, 0.0, 17.4)))
            _add_strut_between(bm_brz, p_lo, p_hi, 0.21, 0.18, segs=8, uv_scale=0.26)
            p_lo2 = tuple(out * 4.55 + tang * sgn + Vector((0.0, 0.0, 18.0)))
            p_hi2 = tuple(out * 2.55 + tang * sgn + Vector((0.0, 0.0, 25.4)))
            _add_strut_between(bm_gun, p_lo2, p_hi2, 0.17, 0.15, segs=8, uv_scale=0.26)

        # Heavy rock-anchored buttress footing shoe at ground (`R = 8.05 m`, `Z = 0..2.5 m`)
        foot_c = out * 7.95 + Vector((0.0, 0.0, 1.25))
        _add_chamfered_box(bm_pln, tuple(foot_c), (2.55, 2.65, 2.50), rot_xyz=(0.0, 0.0, ang), bevel=0.14, uv_scale=0.16)

    # =========================================================================
    # C. FLUTED OCTAGONAL MONUMENTAL CORE TOWER (3 TIERS, Z = 4.2 .. 47.0 m)
    # =========================================================================
    _add_tapered_prism_z(bm_tit, 8, 4.20, 17.50, 4.05, 3.55, rot_offset_rad=oct_off, uv_scale=0.11)
    _add_tapered_prism_z(bm_tit, 8, 17.50, 32.00, 3.42, 2.95, rot_offset_rad=oct_off, uv_scale=0.11)
    _add_tapered_prism_z(bm_tit, 8, 32.00, 46.80, 2.84, 2.46, rot_offset_rad=oct_off, uv_scale=0.11)

    for z_col, r_col in ((17.1, 3.65), (31.6, 3.05), (45.8, 2.58)):
        _add_tapered_prism_z(bm_gun, 8, z_col - 0.62, z_col + 0.62, r_col, r_col, rot_offset_rad=oct_off, uv_scale=0.16)

    # 8 continuous beveled corner armor pilasters climbing the full shaft
    for k in range(8):
        ang = oct_off + k * (math.tau / 8.0)
        ca, sa = math.cos(ang), math.sin(ang)
        out = Vector((ca, sa, 0.0))
        tang = Vector((-sa, ca, 0.0))
        rib_secs = [
            (out * 4.08 + Vector((0.0, 0.0, 4.3)), tang, out, 0.28, 0.32),
            (out * 3.54 + Vector((0.0, 0.0, 17.5)), tang, out, 0.25, 0.28),
            (out * 2.96 + Vector((0.0, 0.0, 32.0)), tang, out, 0.22, 0.25),
            (out * 2.50 + Vector((0.0, 0.0, 46.5)), tang, out, 0.20, 0.22),
        ]
        _add_swept_quad_beam(bm_gun if k % 2 == 0 else bm_brz, rib_secs, uv_scale=0.20)

    # 12 Deeply Recessed Louvered Plasma Emitter Bays (4 cardinal faces x 3 tiers!)
    bay_tiers = [
        (6.0, 15.2, 3.48, 2.15, 11),
        (19.4, 29.4, 2.92, 1.85, 10),
        (33.8, 43.4, 2.42, 1.58, 9),
    ]
    for z0, z1, r_face, w_bay, n_louv in bay_tiers:
        for k in range(4):
            _add_recessed_louver_bay(
                bm_tit, bm_gun, bm_brz, bm_emit,
                angle_rad=k * (math.tau / 4.0),
                radius_face=r_face,
                z0=z0,
                z1=z1,
                width=w_bay,
                n_louvers=n_louv,
            )

    # =========================================================================
    # D. 3 CANTILEVERED MONUMENTAL HARMONIC EMITTER RINGS (Z = 17.3, 31.8, 45.6 m)
    # =========================================================================
    ring_specs = [
        (17.3, 3.55, 6.10, 1.55),
        (31.8, 2.95, 5.25, 1.40),
        (45.6, 2.48, 4.45, 1.28),
    ]
    for z_r, r_core, r_out, h_r in ring_specs:
        hh = h_r * 0.5
        _add_lathe_ring(
            bm_tit,
            [
                (r_out - 0.95, z_r + hh * 0.25),
                (r_out - 0.16, z_r + hh * 0.25),
                (r_out, z_r + hh * 0.48),
                (r_out, z_r + hh * 0.84),
                (r_out - 0.20, z_r + hh),
                (r_out - 1.05, z_r + hh),
                (r_out - 1.18, z_r + hh * 0.60),
            ],
            segs=32,
            uv_scale=0.16,
        )
        _add_lathe_ring(
            bm_tit,
            [
                (r_out - 1.05, z_r - hh),
                (r_out - 0.20, z_r - hh),
                (r_out, z_r - hh * 0.84),
                (r_out, z_r - hh * 0.48),
                (r_out - 0.16, z_r - hh * 0.25),
                (r_out - 0.95, z_r - hh * 0.25),
                (r_out - 1.18, z_r - hh * 0.60),
            ],
            segs=32,
            uv_scale=0.16,
        )
        _add_lathe_ring(
            bm_gun,
            [
                (r_out - 1.15, z_r - hh * 0.58),
                (r_out - 0.44, z_r - hh * 0.58),
                (r_out - 0.44, z_r + hh * 0.58),
                (r_out - 1.15, z_r + hh * 0.58),
            ],
            segs=32,
            uv_scale=0.20,
        )
        _add_lathe_ring(
            bm_emit,
            [
                (r_out - 0.48, z_r - hh * 0.30),
                (r_out - 0.22, z_r - hh * 0.24),
                (r_out - 0.22, z_r + hh * 0.24),
                (r_out - 0.48, z_r + hh * 0.30),
            ],
            segs=32,
            uv_scale=0.32,
            cylindrical_uv=True,
            u_tiles=10.0,
        )
        for k in range(8):
            ang = k * (math.tau / 8.0)
            ca, sa = math.cos(ang), math.sin(ang)
            r_mid = 0.5 * (r_core + r_out - 0.95)
            span = (r_out - 0.80) - (r_core - 0.35)
            _add_chamfered_box(bm_gun, (ca * r_mid, sa * r_mid, z_r), (span, 0.48, h_r * 0.76), rot_xyz=(0.0, 0.0, ang), bevel=0.05, uv_scale=0.20)
        for k in range(16):
            ang = (k + 0.5) * (math.tau / 16.0)
            ca, sa = math.cos(ang), math.sin(ang)
            _add_chamfered_box(bm_brz, (ca * (r_out - 0.16), sa * (r_out - 0.16), z_r), (0.40, 0.24, h_r * 1.06), rot_xyz=(0.0, 0.0, ang), bevel=0.03, uv_scale=0.32)

    # =========================================================================
    # E. 4 ANGULAR STEPPED STAR WARS CONDENSER FIN ARRAYS (Z = 20.0 .. 44.5 m)
    # =========================================================================
    # Crisp angular stepped sci-fi architectural fins (NOT smooth banana curves!)
    for k in range(4):
        ang = math.radians(45.0 + k * 90.0)
        ca, sa = math.cos(ang), math.sin(ang)
        out = Vector((ca, sa, 0.0))
        tang = Vector((-sa, ca, 0.0))

        # Lower tier condenser wing (Z = 20.5 .. 30.8 m)
        fin_lo = [
            (out * 3.85 + Vector((0.0, 0.0, 20.2)), tang, out, 0.26, 0.90),
            (out * 5.20 + Vector((0.0, 0.0, 22.8)), tang, out, 0.24, 1.55),
            (out * 5.05 + Vector((0.0, 0.0, 29.5)), tang, out, 0.22, 1.35),
            (out * 3.65 + Vector((0.0, 0.0, 31.2)), tang, out, 0.18, 0.72),
        ]
        _add_swept_quad_beam(bm_tit, fin_lo, uv_scale=0.14)
        # Upper tier condenser wing (Z = 33.0 .. 44.2 m)
        fin_hi = [
            (out * 3.30 + Vector((0.0, 0.0, 32.8)), tang, out, 0.22, 0.78),
            (out * 4.45 + Vector((0.0, 0.0, 35.0)), tang, out, 0.20, 1.28),
            (out * 4.15 + Vector((0.0, 0.0, 42.2)), tang, out, 0.18, 1.05),
            (out * 3.00 + Vector((0.0, 0.0, 44.4)), tang, out, 0.15, 0.56),
        ]
        _add_swept_quad_beam(bm_tit, fin_hi, uv_scale=0.14)

        # Champagne-bronze aerodynamic leading-edge harmonic spines on both tiers
        sp_lo = [
            (out * 4.72 + Vector((0.0, 0.0, 20.5)), tang, out, 0.15, 0.22),
            (out * 6.72 + Vector((0.0, 0.0, 23.0)), tang, out, 0.14, 0.24),
            (out * 6.38 + Vector((0.0, 0.0, 29.4)), tang, out, 0.13, 0.22),
            (out * 4.35 + Vector((0.0, 0.0, 31.0)), tang, out, 0.11, 0.18),
        ]
        _add_swept_quad_beam(bm_brz, sp_lo, uv_scale=0.22)
        sp_hi = [
            (out * 4.08 + Vector((0.0, 0.0, 33.0)), tang, out, 0.13, 0.20),
            (out * 5.72 + Vector((0.0, 0.0, 35.2)), tang, out, 0.12, 0.22),
            (out * 5.18 + Vector((0.0, 0.0, 42.0)), tang, out, 0.11, 0.19),
            (out * 3.56 + Vector((0.0, 0.0, 44.2)), tang, out, 0.10, 0.16),
        ]
        _add_swept_quad_beam(bm_brz, sp_hi, uv_scale=0.22)

        # Dark-gunmetal condenser radiator gill ribs stepping across both fin tiers
        for z_g, r_g, l_g in ((24.2, 4.9, 2.55), (27.4, 4.8, 2.45), (36.8, 4.2, 2.15), (40.0, 4.0, 2.00)):
            cg = out * r_g + Vector((0.0, 0.0, z_g))
            _add_chamfered_box(bm_gun, tuple(cg), (l_g, 0.58, 0.36), rot_xyz=(0.0, 0.0, ang), bevel=0.04, uv_scale=0.24)

    # =========================================================================
    # F. COLOSSAL SPLIT ATMOSPHERIC EMITTER CROWN & SPIRE TIPS (Z = 46.2 .. 62.0 m)
    # =========================================================================
    _add_tapered_prism_z(bm_gun, 8, 46.20, 48.20, 3.95, 4.50, rot_offset_rad=oct_off, uv_scale=0.14)
    _add_lathe_ring(
        bm_tit,
        [(2.35, 47.90), (4.48, 47.90), (4.58, 48.28), (4.20, 48.88), (2.45, 48.88), (2.25, 48.32)],
        segs=24,
        uv_scale=0.16,
    )
    _add_tapered_prism_z(bm_emit, 24, 47.75, 48.50, 2.22, 2.05, uv_scale=0.28)

    # 4 Colossal Curved-Inward Armored Ion-Shield Focusing Prongs (N, S, E, W -> Z = 60.5 m!)
    for k in range(4):
        ang = k * (math.tau / 4.0)
        ca, sa = math.cos(ang), math.sin(ang)
        out = Vector((ca, sa, 0.0))
        tang = Vector((-sa, ca, 0.0))

        prong_secs = [
            (out * 3.75 + Vector((0.0, 0.0, 47.4)), tang, out, 0.68, 0.74),
            (out * 4.65 + Vector((0.0, 0.0, 51.6)), tang, out, 0.60, 0.66),
            (out * 4.18 + Vector((0.0, 0.0, 55.6)), tang, out, 0.46, 0.54),
            (out * 3.05 + Vector((0.0, 0.0, 58.9)), tang, out, 0.32, 0.38),
            (out * 2.30 + Vector((0.0, 0.0, 60.6)), tang, out, 0.17, 0.22),
        ]
        _add_swept_quad_beam(bm_tit, prong_secs, uv_scale=0.15)

        rail_secs = [
            (out * 3.05 + Vector((0.0, 0.0, 48.2)), tang, out, 0.24, 0.22),
            (out * 3.92 + Vector((0.0, 0.0, 51.8)), tang, out, 0.22, 0.20),
            (out * 3.55 + Vector((0.0, 0.0, 55.6)), tang, out, 0.19, 0.18),
            (out * 2.58 + Vector((0.0, 0.0, 58.7)), tang, out, 0.15, 0.15),
            (out * 2.04 + Vector((0.0, 0.0, 60.3)), tang, out, 0.11, 0.11),
        ]
        _add_swept_quad_beam(bm_brz, rail_secs, uv_scale=0.22)

        tip_p = out * 2.48 + Vector((0.0, 0.0, 58.2))
        _add_chamfered_box(bm_emit, tuple(tip_p), (0.42, 0.36, 1.48), rot_xyz=(0.0, 0.0, ang), bevel=0.05, uv_scale=0.45)

        # Slender bronze ionosphere calibration needle spire soaring to Z = 62.0 m!
        p_ant0 = tuple(out * 4.65 + Vector((0.0, 0.0, 52.0)))
        p_ant1 = tuple(out * 4.88 + Vector((0.0, 0.0, 62.0)))
        _add_strut_between(bm_brz, p_ant0, p_ant1, 0.14, 0.04, segs=8, uv_scale=0.35)
        _add_chamfered_box(bm_emit, p_ant1, (0.22, 0.22, 0.34), bevel=0.04, uv_scale=0.8)

    # Dual Suspended Concentric Harmonic Focusing Coils inside Emitter Crown (Z = 51.8 m & 56.0 m)
    for z_f, r_f in ((51.8, 2.55), (56.0, 2.12)):
        _add_lathe_ring(
            bm_gun,
            [(r_f - 0.30, z_f - 0.40), (r_f + 0.28, z_f - 0.30), (r_f + 0.28, z_f + 0.30), (r_f - 0.30, z_f + 0.40)],
            segs=24,
            uv_scale=0.26,
        )
        _add_lathe_ring(
            bm_emit,
            [(r_f - 0.36, z_f - 0.18), (r_f - 0.18, z_f - 0.18), (r_f - 0.18, z_f + 0.18), (r_f - 0.36, z_f + 0.18)],
            segs=24,
            uv_scale=0.38,
            cylindrical_uv=True,
            u_tiles=8.0,
        )
        for k in range(4):
            ang = k * (math.tau / 4.0)
            ca, sa = math.cos(ang), math.sin(ang)
            r_outer = 4.20 if z_f < 54.0 else 3.75
            _add_strut_between(bm_brz, (ca * r_f, sa * r_f, z_f), (ca * r_outer, sa * r_outer, z_f), 0.16, 0.17, segs=8)

    # Translucent shimmering atmospheric plasma focal column rising cleanly out of crown well!
    _add_open_flared_cone(bm_fld, z0=47.8, z1=62.0, r0=1.38, r1=2.10, segs=24, v_rings=6, u_tiles=2.0)

    objs = [
        _finalize_obj("pr_shield_pylon_titanium", bm_tit, cache.get("titanium"), smooth=False),
        _finalize_obj("pr_shield_pylon_gunmetal", bm_gun, cache.get("gunmetal"), smooth=False),
        _finalize_obj("pr_shield_pylon_bronze", bm_brz, cache.get("bronze"), smooth=False),
        _finalize_obj("pr_shield_pylon_plinth", bm_pln, cache.get("plinth"), smooth=False),
        _finalize_obj("pr_shield_pylon_emitter", bm_emit, cache.get("emitter_core"), smooth=True),
        _finalize_obj("pr_shield_pylon_crown_field", bm_fld, cache.get("ray_core"), smooth=True, recalc_normals=False),
    ]
    objs = [o for o in objs if o is not None]
    # Scale uniformly to true colossal 1:1 231tel world scale (`112.0 m` tall, `~22.5 m` base span ->
    # towers majestically above the 122-153 m blasted cliff rims & 400 m offshore coastal bay!)
    pylon_xy_scale = 1.52
    pylon_z_scale = 1.80
    for o in objs:
        for v in o.data.vertices:
            v.co.x *= pylon_xy_scale
            v.co.y *= pylon_xy_scale
            v.co.z *= pylon_z_scale
        # Tighten structural UV tiling 1.75x so 1024px armor plate seams, rivets, coastal salt streaks
        # & duracrete pores read razor-crisp in macro close-ups on the 112m colossus!
        if o.name in (
            "pr_shield_pylon_titanium",
            "pr_shield_pylon_gunmetal",
            "pr_shield_pylon_bronze",
            "pr_shield_pylon_plinth",
        ):
            uv_layer = o.data.uv_layers.active
            if uv_layer is not None:
                for lp in uv_layer.data:
                    lp.uv.x *= 1.18
                    lp.uv.y *= 1.18
        o.data.update()
    return objs


# ---------------------------------------------------------------------------
# 2. Colossal 360-Deg Volumetric Atmospheric Shield Ray Assembly (`H = 340.0 m`)
#    (Zero 3-prong pitchfork, zero 2D side-collapse, zero flat UFO discs!)
# ---------------------------------------------------------------------------

def build_shield_ray(cache: ShieldMaterialCache) -> list[bpy.types.Object]:
    bm_core = bmesh.new()
    bm_sheath = bmesh.new()
    bm_collar = bmesh.new()
    bm_vane = bmesh.new()

    # 1. MASSIVE Central Sky-Piercing Plasma Column (`r = 3.2 -> 18.0 m`, `Z = 0..340 m`)
    _add_open_flared_cone(bm_core, z0=0.0, z1=340.0, r0=3.20, r1=18.00, segs=24, v_rings=14, u_tiles=2.0, twist_rad=0.35)

    # 2. Spiraling Mid Harmonic Hex-Containment Sheath (`r = 6.5 -> 36.0 m`, `Z = 0..336 m`)
    _add_open_flared_cone(bm_sheath, z0=0.0, z1=336.0, r0=6.50, r1=36.00, segs=32, v_rings=14, u_tiles=3.0, twist_rad=-0.55)

    # 3. Broad Outer Atmospheric Ionospheric Dispersion Halo (`r = 11.5 -> 60.0 m`, `Z = 0..326 m`)
    _add_open_flared_cone(bm_sheath, z0=0.0, z1=326.0, r0=11.50, r1=60.00, segs=32, v_rings=14, u_tiles=4.0, flare_pow=1.25)

    # 4. 2 Subtle Lower/Mid Harmonic Wave Collars tucked INSIDE the beam envelope (ZERO protruding upper cup/rim!)
    #    Each collar fades strictly to alpha == 0.000 at BOTH bottom (v<=0.06) AND top (v>=0.70)!
    _add_volumetric_bell_collar(bm_collar, z0=12.0, z1=96.0,  r0=5.0, r1=13.0, belly_bulge=2.2, segs=32, v_rings=8, u_tiles=3.0)
    _add_volumetric_bell_collar(bm_collar, z0=68.0, z1=164.0, r0=9.5, r1=19.5, belly_bulge=2.8, segs=32, v_rings=8, u_tiles=3.0)

    # 5. 8 Radially Distributed 360-Deg Volumetric Light-Ray Vanes (22.5-deg intervals -> IDENTICAL colossal width from FRONT, 3/4, SIDE & REAR!)
    for k in range(8):
        _add_ray_vane_ribbon(
            bm_vane,
            z0=0.0,
            z1=340.0,
            w0=18.0,
            w1=94.0,
            yaw_rad=k * (math.pi / 8.0),
            v_rings=14,
        )

    # 6. 6 Azimuthally Symmetric Gently Curving 3D Atmospheric Canopy Flux Filaments (60-deg full-circle radial symmetry!)
    #    Fans gracefully outward & spirals softly into the upper sky -> full square XY footprint (~125 x 125 x 340 m)!
    for k in range(6):
        az0 = math.radians(k * 60.0 + 15.0)
        _add_curved_3d_canopy_filament(
            bm_core,
            az0_rad=az0,
            z0=6.0,
            z1=286.0,
            r_start=4.0,
            r_end=50.0,
            tube_r0=1.25,
            tube_r1=5.40,
            twist_rad=0.46,
            segs=12,
            v_rings=14,
        )
        _add_curved_3d_canopy_filament(
            bm_sheath,
            az0_rad=az0,
            z0=6.0,
            z1=278.0,
            r_start=4.0,
            r_end=50.0,
            tube_r0=2.55,
            tube_r1=10.80,
            twist_rad=0.46,
            segs=14,
            v_rings=14,
        )

    objs = [
        _finalize_obj("pr_shield_ray_core", bm_core, cache.get("ray_core"), smooth=True, recalc_normals=False),
        _finalize_obj("pr_shield_ray_sheath", bm_sheath, cache.get("ray_sheath"), smooth=True, recalc_normals=False),
        _finalize_obj("pr_shield_ray_collars", bm_collar, cache.get("ray_collar"), smooth=True, recalc_normals=False),
        _finalize_obj("pr_shield_ray_vanes", bm_vane, cache.get("ray_vane"), smooth=True, recalc_normals=False),
    ]
    return [o for o in objs if o is not None]


# ---------------------------------------------------------------------------
# 3. Sweeping Translucent Atmospheric Shield Containment Curtain (`92 x 230 m`)
# ---------------------------------------------------------------------------

def build_shield_curtain(cache: ShieldMaterialCache) -> list[bpy.types.Object]:
    bm_hex = bmesh.new()
    bm_shim = bmesh.new()

    def _add_curved_curtain(
        bm: bmesh.types.BMesh,
        span_w: float,
        height: float,
        bow_y: float,
        y_offset: float,
        u_segs: int = 24,
        v_segs: int = 16,
    ) -> None:
        uv_layer = bm.loops.layers.uv.verify()
        grid: list[list[bmesh.types.BMVert]] = []
        for iv in range(v_segs + 1):
            tv = iv / v_segs
            z = height * tv
            # Graceful atmospheric dome lean as the curtain climbs 230 m skyward!
            dome_lean_y = -13.5 * (tv ** 1.72)
            row = []
            for iu in range(u_segs + 1):
                tu = iu / u_segs
                x = (tu - 0.5) * span_w
                arch = bow_y * math.sin(tu * math.pi)
                y = y_offset + arch + dome_lean_y
                row.append(bm.verts.new((x, y, z)))
            grid.append(row)
        for iv in range(v_segs):
            v0, v1 = iv / v_segs, (iv + 1) / v_segs
            for iu in range(u_segs):
                u0, u1 = iu / u_segs, (iu + 1) / u_segs
                f = bm.faces.new((grid[iv][iu], grid[iv][iu + 1], grid[iv + 1][iu + 1], grid[iv + 1][iu]))
                for lp, uv in zip(f.loops, ((u0, v0), (u1, v0), (u1, v1), (u0, v1))):
                    lp[uv_layer].uv = uv

    # Primary razor-crisp equilateral-hex atmospheric curtain (`98 m wide x 235 m tall` -> exact 231tel pylon spacing!)
    _add_curved_curtain(bm_hex, span_w=98.0, height=235.0, bow_y=5.4, y_offset=0.0, u_segs=24, v_segs=16)

    # Secondary counter-drifting golden-emerald harmonic shimmer veil offset +0.95 m for parallax depth!
    _add_curved_curtain(bm_shim, span_w=96.0, height=228.0, bow_y=5.1, y_offset=0.95, u_segs=20, v_segs=14)

    objs = [
        _finalize_obj("pr_shield_curtain_hex", bm_hex, cache.get("curtain_hex"), smooth=True, recalc_normals=False),
        _finalize_obj("pr_shield_curtain_shimmer", bm_shim, cache.get("curtain_shimmer"), smooth=True, recalc_normals=False),
    ]
    return [o for o in objs if o is not None]


# ---------------------------------------------------------------------------
# 4. Exterior Dead Chaos Waste Badlands Sector (`540 x 260 x 88 m`)
#    Orbitally annihilated Telos IV wasteland STRICTLY beyond the Restoration
#    Shield walls: ZERO vegetation, jagged scorched obsidian ridges, craters,
#    rust-red iron-oxide slag plateaus, and sunken toxic yellow-green acid basins!
# ---------------------------------------------------------------------------

def build_chaos_waste_sector(cache: ShieldMaterialCache) -> list[bpy.types.Object]:
    """Continuous organic blasted volcanic badlands & terraced obsidian mesas with sunken
    sulfuric acid crater basins -- ZERO rectangular diorama slab, ZERO bolted-on hat cones,
    ZERO hollow underside, ZERO red backfaces, ZERO vegetation!"""
    bm_rock = bmesh.new()
    bm_acid = bmesh.new()

    span_x = 540.0
    span_y = 260.0
    nx, ny = 72, 40

    def _organic_mask(ux: float, uy: float) -> float:
        """Organic warped elliptical-crescent footprint tapering cleanly to Z = 0 on all sides."""
        ang = math.atan2(uy, ux)
        lobe = (
            1.0
            + 0.13 * math.sin(ang * 3.0 + 0.6)
            + 0.08 * math.cos(ang * 5.0 - 0.4)
            + 0.05 * math.sin(ang * 7.0 + 1.2)
        )
        r_ell = math.hypot(ux / 0.96, (uy - 0.05 * (ux * ux - 0.4)) / 0.90) / lobe
        t = max(0.0, min(1.0, (0.98 - r_ell) / 0.30))
        return t * t * (3.0 - 2.0 * t)

    def _waste_height(x: float, y: float) -> float:
        ux = x / (span_x * 0.5)
        uy = y / (span_y * 0.5)
        mask = _organic_mask(ux, uy)
        if mask <= 1e-4:
            return 0.0

        # Asymmetric rising blasted badlands massif toward outer horizon (+uy)
        back_rise = 10.0 + 44.0 * max(0.0, (uy + 0.60) / 1.60) ** 1.35

        # Stratified flat-topped terraced volcanic mesas + cleaved fault canyons
        w1 = math.sin(x * 0.015 + math.cos(y * 0.022) * 1.6)
        w2 = math.cos(x * 0.029 - y * 0.026 + 0.8)
        w3 = math.sin(x * 0.061 + y * 0.051 - 0.5)
        raw_mesa = 26.0 * (0.5 + 0.5 * w1) + 17.0 * abs(w2) ** 0.78 + 7.5 * (0.5 + 0.5 * w3)
        step_h = 13.5
        q = raw_mesa / step_h
        frac = q - math.floor(q)
        terraced = (math.floor(q) + (frac * frac * (3.0 - 2.0 * frac)) ** 1.65) * step_h

        # Continuous sculpted asymmetric volcanic escarpment mesas built directly into the heightfield!
        m_west = 58.0 * math.exp(-(((x + 148.0) / 68.0) ** 2 + ((y - 34.0) / 40.0) ** 2))
        m_mid = 84.0 * math.exp(-(((x - 16.0) / 76.0) ** 2 + ((y - 44.0) / 44.0) ** 2)) * (0.82 + 0.18 * math.cos(x * 0.055 + y * 0.04))
        m_east = 66.0 * math.exp(-(((x - 158.0) / 66.0) ** 2 + ((y - 28.0) / 40.0) ** 2))
        # Cleave dramatic flat-slanted tectonic table caps into the peaks (natural canyon mesas!)
        massif = min(74.0, m_west + m_mid + m_east) + 9.0 * abs(math.sin(x * 0.042 - y * 0.036))

        # 3 blasted orbital-bombardment impact craters holding murky yellow-amber sulfuric acid basins
        crater_specs = [
            (-128.0, -24.0, 50.0, 18.0, 11.0),
            (+36.0,  -8.0,  58.0, 20.0, 12.5),
            (+160.0, -24.0, 46.0, 16.0, 10.0),
        ]
        crater_delta = 0.0
        for cx, cy, cr, depth, rim_h in crater_specs:
            d = math.hypot(x - cx, y - cy) / cr
            if d < 1.65:
                if d < 0.80:
                    t = d / 0.80
                    crater_delta -= depth * (1.0 - t * t) ** 1.4
                else:
                    crater_delta += rim_h * math.exp(-((d - 1.00) / 0.24) ** 2)

        return max(0.0, (back_rise + terraced + massif + crater_delta) * mask)

    uv_layer = bm_rock.loops.layers.uv.verify()
    z_arr = [[0.0] * (nx + 1) for _ in range(ny + 1)]
    xy_arr: list[list[tuple[float, float]]] = [[(0.0, 0.0)] * (nx + 1) for _ in range(ny + 1)]
    for iy in range(ny + 1):
        y = (iy / ny - 0.5) * span_y
        for ix in range(nx + 1):
            x = (ix / nx - 0.5) * span_x
            xy_arr[iy][ix] = (x, y)
            if ix == 0 or ix == nx or iy == 0 or iy == ny:
                z_arr[iy][ix] = 0.0
            else:
                z_arr[iy][ix] = _waste_height(x, y)

    # Mark active non-flat quads & ground every outer-edge vertex strictly to Z=0.0 (zero hollow arch!)
    active = [[False] * nx for _ in range(ny)]
    for iy in range(ny):
        for ix in range(nx):
            if max(z_arr[iy][ix], z_arr[iy][ix + 1], z_arr[iy + 1][ix + 1], z_arr[iy + 1][ix]) > 0.25:
                active[iy][ix] = True

    verts: list[list[bmesh.types.BMVert | None]] = [[None] * (nx + 1) for _ in range(ny + 1)]
    for iy in range(ny + 1):
        for ix in range(nx + 1):
            adj_active = 0
            adj_total = 0
            for dy in (-1, 0):
                for dx in (-1, 0):
                    qy, qx = iy + dy, ix + dx
                    if 0 <= qy < ny and 0 <= qx < nx:
                        adj_total += 1
                        if active[qy][qx]:
                            adj_active += 1
            if adj_active == 0:
                continue
            x, y = xy_arr[iy][ix]
            # Ground boundary vertices flush to Z = 0.0 -> watertight zero-gap skirt from every angle!
            z = 0.0 if adj_active < adj_total else z_arr[iy][ix]
            verts[iy][ix] = bm_rock.verts.new((x, y, z))

    for iy in range(ny):
        for ix in range(nx):
            if not active[iy][ix]:
                continue
            v00 = verts[iy][ix]
            v10 = verts[iy][ix + 1]
            v11 = verts[iy + 1][ix + 1]
            v01 = verts[iy + 1][ix]
            f = bm_rock.faces.new((v00, v10, v11, v01))
            for lp in f.loops:
                lp[uv_layer].uv = (lp.vert.co.x * 0.022, lp.vert.co.y * 0.022)

    # Sunken murky yellow-amber sulfuric acid basins nestled inside the 3 orbital impact craters
    acid_uv = bm_acid.loops.layers.uv.verify()
    for cx, cy, cr, _, _ in [
        (-128.0, -24.0, 50.0, 18.0, 11.0),
        (+36.0,  -8.0,  58.0, 20.0, 12.5),
        (+160.0, -24.0, 46.0, 16.0, 10.0),
    ]:
        pool_r = cr * 0.56
        z_pool = _waste_height(cx, cy) + 4.2
        segs = 20
        ctr = bm_acid.verts.new((cx, cy, z_pool))
        ring = []
        for k in range(segs):
            ang = (k / segs) * math.tau
            jag = 0.84 + 0.24 * math.sin(ang * 3.0 + cx * 0.04)
            ring.append(bm_acid.verts.new((cx + math.cos(ang) * pool_r * jag, cy + math.sin(ang) * pool_r * jag, z_pool)))
        for k in range(segs):
            kn = (k + 1) % segs
            f = bm_acid.faces.new((ctr, ring[k], ring[kn]))
            for lp in f.loops:
                lp[acid_uv].uv = ((lp.vert.co.x - cx) * 0.032 + 0.5, (lp.vert.co.y - cy) * 0.032 + 0.5)

    for f in bm_rock.faces:
        if f.normal.z < 0.0:
            f.normal_flip()

    objs = [
        _finalize_obj("pr_chaos_waste_badlands", bm_rock, cache.get("chaos_slag"), smooth=False, recalc_normals=False),
        _finalize_obj("pr_chaos_waste_acid_pools", bm_acid, cache.get("chaos_acid"), smooth=True, recalc_normals=False),
    ]
    return [o for o in objs if o is not None]


# ---------------------------------------------------------------------------
# Entry Point
# ---------------------------------------------------------------------------

def parse_args(argv: list[str]) -> argparse.Namespace:
    if "--" in argv:
        argv = argv[argv.index("--") + 1 :]
    else:
        argv = []
    p = argparse.ArgumentParser(description="Build 231tel Colossal Ithorian Restoration Shield GLBs.")
    p.add_argument("--pack-dir", type=Path, default=Path(r"C:\Users\Jack\project-redemption\pack"))
    p.add_argument("--only", type=str, default="", help="Comma-separated subset: pylon,ray,curtain")
    return p.parse_args(argv)


def main() -> None:
    args = parse_args(sys.argv)
    models_dir = args.pack_dir / "models"
    tex_dir = args.pack_dir / "textures"
    models_dir.mkdir(parents=True, exist_ok=True)
    tex_dir.mkdir(parents=True, exist_ok=True)

    only = {s.strip().lower() for s in args.only.split(",") if s.strip()}
    targets = [
        ("pylon", "pr_tel_surf_shield_pylon", build_shield_pylon, 0.0),
        ("ray", "pr_tel_surf_shield_ray", build_shield_ray, 0.0),
        ("curtain", "pr_tel_surf_shield_curtain", build_shield_curtain, 0.0),
        ("waste", "pr_tel_surf_chaos_waste", build_chaos_waste_sector, 0.0),
    ]

    with tempfile.TemporaryDirectory(prefix="pr_tel_shields_") as tmp_str:
        cache = ShieldMaterialCache(Path(tmp_str), tex_out_dir=tex_dir)
        for key, stem, fn, min_z in targets:
            if only and key not in only:
                continue
            clear_scene()
            cache.reset_for_scene()
            objs = fn(cache)
            out_glb = models_dir / f"{stem}.glb"
            bmin, bmax = export_odyssey_glb(objs, out_glb, target_min_z=min_z)
            tris = sum(len(o.data.polygons) for o in objs if o.type == "MESH")
            kb = out_glb.stat().st_size / 1024.0
            sx, sy, sz = bmax[0] - bmin[0], bmax[1] - bmin[1], bmax[2] - bmin[2]
            print(
                f"  [OK] {out_glb.name:34s} | tris={tris:6d} | {kb:7.1f} KB | "
                f"size=({sx:6.2f}, {sy:6.2f}, {sz:6.2f}) | "
                f"min=({bmin[0]:+6.2f},{bmin[1]:+6.2f},{bmin[2]:+6.2f}) "
                f"max=({bmax[0]:+6.2f},{bmax[1]:+6.2f},{bmax[2]:+6.2f})"
            )


if __name__ == "__main__":
    main()
