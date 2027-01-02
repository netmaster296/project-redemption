#!/usr/bin/env python3
"""
Project Redemption — Complete 3951 BBY KOTOR II Melee Weapons PBR Overhaul Generator
(Headless Blender 4.5 + NumPy, 100% Clean-Room Procedural)

Generates:
  - `pack/models/pr_wpn_*.glb` (22 distinct hero PBR weapon sculpts covering all 41 retail melee MDLs)
  - `pack/weapon_models.toml`  (strictly allowlisted melee weapon manifest; ZERO lightsabers or blasters!)

Every exported `.glb`:
  - Uses native KOTOR II `+Z`-up (`export_yup=False`, `extras.odyssey_z_up = true`).
  - Preserves exact retail KOTOR II grip origin `(0, 0, 0)` at `rhand`/`lhand`, `+Z` blade axis,
    `+Y` primary razor cutting edge, `±X` thin blade flat, and exact emitter nozzle Z-heights
    (`w_stunbaton_005` Plasma Torch sparks at Z=0.227..0.243; `w_forcepike_001` SparkImmeter at Z=1.177).
  - Names all materials `pr_wpn_*` to activate Bit 4 (`16`) in `hemi_flags` (`redeemed_pbr.wgsl`):
      * Disables ground-contact AO darkening on held weapons (`local_pos.z ~ 0`).
      * Enables directional honed-steel anisotropic blade sheen on metallic blades (`emissive_boost >= 1.0`).
      * Enables lore-accurate 3951 BBY ultrasonic vibro-resonance (subtle standing-wave edge shimmer
        + 0.55 mm damped free-blade micro-tremor) ONLY on vibro-weapons (`pulse_hz > 4.0`)!
  - Implements true telescoping 3-segment animation on Quarterstaffs (`w_qtrstaff_001..003`) via
    `pr_lid` / `open_offset` driven by retail `powerup` / `powered` / `powerdown` / `off` clips.

Run via Blender 4.5 headless:
  & "C:\\Program Files\\Blender Foundation\\Blender 4.5\\blender.exe" --background -t 4 --python tools/assets/build_melee_weapons_glb.py
"""

from __future__ import annotations

import argparse
import math
import sys
import tempfile
from pathlib import Path
from typing import Callable

import bmesh
import bpy
import numpy as np
from mathutils import Euler, Matrix, Vector

SCRIPT_DIR = Path(__file__).resolve().parent
REPO_ROOT = SCRIPT_DIR.parent.parent
if str(SCRIPT_DIR) not in sys.path:
    sys.path.insert(0, str(SCRIPT_DIR))

from build_env_pbr_lib import (  # noqa: E402
    auto_box_uv,
    brushed_noise,
    clear_scene,
    ensure_positive_uvs,
    export_odyssey_glb,
    fbm,
    height_to_normal,
    make_pbr_mat,
)


# ---------------------------------------------------------------------------
# 1. Weapon PBR Material Library (All `pr_wpn_*` -> Bit 4 Weapon Path)
# ---------------------------------------------------------------------------

def _make_honed_blade_maps(
    size: int,
    seed: int,
    spine_rgb: tuple[float, float, float],
    bevel_rgb: tuple[float, float, float],
    fuller_dark: float = 0.70,
    spine_rough: float = 0.36,
    bevel_rough: float = 0.15,
    damascus: float = 0.0,
    gold_inlay: bool = False,
    heat_temper: bool = False,
) -> tuple[np.ndarray, np.ndarray, np.ndarray]:
    """
    Generates 512x512 blade-space PBR maps where:
      - U (x): 0.0 = -Y spine -> 0.34 = fuller trough -> 0.56 = shinogi bevel ridge -> 1.0 = +Y razor edge
      - V (y): 0.0 = hilt/ricasso -> 1.0 = blade tip
    Produces dramatic contrast between brushed/forged fuller & mirror-honed razor bevel so
    GGX specular + Bit 4 anisotropic sheen + ultrasonic resonance light up the cutting edge!
    """
    yy, xx = np.mgrid[0:size, 0:size].astype(np.float32) / size
    # Vertical brushing along blade length (axis=0) + fine diagonal whetstone honing on bevel
    br_len = brushed_noise(size, size, seed + 1, horiz=False)
    br_cross = brushed_noise(size, size, seed + 7, horiz=True)
    n_fine = fbm(size, size, seed + 13, octaves=5)
    n_micro = fbm(size, size, seed + 29, octaves=4)

    # Smooth bevel transition mask: 0 on spine/flat/fuller, 1 on hollow-ground cutting bevel
    bevel_t = np.clip((xx - 0.54) / 0.10, 0.0, 1.0)
    bevel_t = bevel_t * bevel_t * (3.0 - 2.0 * bevel_t)
    # Recessed fuller band (u in 0.22..0.44)
    fuller_d = np.abs(xx - 0.33) / 0.11
    fuller_m = np.clip(1.0 - fuller_d * fuller_d, 0.0, 1.0) * np.clip((yy - 0.06) / 0.06, 0.0, 1.0) * np.clip((0.86 - yy) / 0.08, 0.0, 1.0)
    # Crisp shinogi grind ridge line at u = 0.56
    ridge_m = np.exp(-((xx - 0.56) / 0.014) ** 2)
    # Ultra-bright honed razor micro-edge right at u > 0.88
    razor_m = np.clip((xx - 0.86) / 0.14, 0.0, 1.0)

    # Optional folded Beskar / Damascus wave pattern on flat & fuller
    dam_wave = np.zeros_like(xx)
    if damascus > 0.0:
        w_phase = (xx * 18.0 + yy * 6.0 + n_fine * 5.2) * math.pi
        dam_wave = (0.5 + 0.5 * np.sin(w_phase)) * (1.0 - bevel_t * 0.82) * damascus

    # Fine diagonal whetstone grind streaks on the bevel
    diag = np.sin((xx * 68.0 + yy * 26.0 + n_micro * 1.4) * math.pi) * 0.5 + 0.5
    honing = (br_cross * 0.65 + diag * 0.35) * bevel_t + br_len * (1.0 - bevel_t)

    # Albedo
    sr, sg, sb = spine_rgb
    br, bg, bb = bevel_rgb
    al_r = sr * (1.0 - bevel_t) + br * bevel_t
    al_g = sg * (1.0 - bevel_t) + bg * bevel_t
    al_b = sb * (1.0 - bevel_t) + bb * bevel_t

    # Grain + fuller darkening + shinogi highlight + razor gleam
    grain = (honing - 0.5) * 0.13 + (n_fine - 0.5) * 0.07 - dam_wave * 0.14
    fuller_mult = 1.0 - fuller_m * (1.0 - fuller_dark)
    al_r = (al_r + grain) * fuller_mult + ridge_m * 0.10 + razor_m * 0.08
    al_g = (al_g + grain) * fuller_mult + ridge_m * 0.11 + razor_m * 0.09
    al_b = (al_b + grain) * fuller_mult + ridge_m * 0.12 + razor_m * 0.11

    if gold_inlay:
        inlay = ((xx > 0.06) & (xx < 0.14) & (yy > 0.05) & (yy < 0.72)).astype(np.float32)
        inlay *= (0.75 + 0.25 * np.sin(yy * math.tau * 18.0))
        al_r = al_r * (1.0 - inlay) + 0.78 * inlay
        al_g = al_g * (1.0 - inlay) + 0.60 * inlay
        al_b = al_b * (1.0 - inlay) + 0.24 * inlay

    if heat_temper:
        # Subtle industrial heat-temper band near ricasso/spine (warm straw -> faint cobalt blue)
        tband = np.exp(-((yy - 0.18) / 0.10) ** 2) * (1.0 - bevel_t * 0.65)
        al_r = al_r + tband * 0.06
        al_g = al_g - tband * 0.02
        al_b = al_b + tband * 0.08

    albedo = np.clip(np.stack([al_r, al_g, al_b], axis=-1), 0.04, 0.96).astype(np.float32)

    # Height -> crisp normal map (fuller recess + shinogi bevel ridge + honing striations)
    h_map = (
        0.55
        + 0.07 * honing
        + 0.04 * n_micro
        - 0.34 * fuller_m
        + 0.16 * ridge_m
        - 0.06 * dam_wave
    )
    normal = height_to_normal(np.clip(h_map, 0.0, 1.0), strength=2.6)

    # ORM: R=AO (darkened inside fuller), G=Roughness (low 0.13..0.18 on razor bevel, 0.32..0.44 on spine/fuller), B=Metallic
    ao = np.clip(0.98 - 0.26 * fuller_m - 0.06 * (1.0 - n_fine), 0.58, 1.0)
    rough = (
        spine_rough * (1.0 - bevel_t)
        + bevel_rough * bevel_t
        + (0.5 - honing) * 0.08
        + 0.09 * fuller_m
        + 0.06 * dam_wave
        - 0.04 * razor_m
    )
    rough = np.clip(rough, 0.11, 0.62)
    metal = np.clip(0.89 + 0.08 * bevel_t - 0.06 * fuller_m + 0.03 * razor_m, 0.78, 0.98)
    orm = np.stack([ao, rough, metal], axis=-1).astype(np.float32)
    return albedo, normal, orm


class WeaponMaterialCache:
    """Clean-room Star Wars 3951 BBY melee weapon PBR material cache (all `pr_wpn_*`)."""

    def __init__(self, tmp_dir: Path):
        self.tmp_dir = tmp_dir
        self._specs: dict[str, dict] = {}
        self._scene_mats: dict[str, bpy.types.Material] = {}
        self._build_specs()

    def reset_for_scene(self) -> None:
        self._scene_mats.clear()

    def get(self, key: str) -> bpy.types.Material:
        if key not in self._scene_mats:
            self._scene_mats[key] = make_pbr_mat(f"pr_wpn_{key}", self.tmp_dir, **self._specs[key])
        return self._scene_mats[key]

    def _build_specs(self) -> None:
        S = 512
        # --- Honed Metallic Blades (Bit 4 ON; pulse_hz > 4.0 activates ultrasonic vibro-resonance!) ---
        blade_defs = [
            # (key, seed, spine_rgb, bevel_rgb, fuller_dark, spine_r, bevel_r, damascus, gold_inlay, temper, pulse_hz, sheen_boost)
            ("blade_durasteel_vibro", 101, (0.44, 0.47, 0.52), (0.84, 0.88, 0.93), 0.68, 0.36, 0.14, 0.00, False, False, 32.0, 1.25),
            ("blade_cutter_vibro",    107, (0.32, 0.35, 0.39), (0.85, 0.89, 0.94), 0.64, 0.40, 0.14, 0.00, False, True,  38.0, 1.32),
            ("blade_echani_vibro",    113, (0.64, 0.68, 0.74), (0.91, 0.94, 0.98), 0.76, 0.28, 0.12, 0.00, False, False, 34.0, 1.30),
            ("blade_sith_vibro",      127, (0.15, 0.16, 0.19), (0.86, 0.89, 0.95), 0.55, 0.42, 0.13, 0.22, False, False, 30.0, 1.34),
            ("blade_mando_vibro",     137, (0.36, 0.39, 0.43), (0.86, 0.89, 0.94), 0.66, 0.36, 0.14, 0.55, False, False, 30.0, 1.26),
            ("blade_ancient_vibro",   149, (0.24, 0.29, 0.37), (0.88, 0.91, 0.96), 0.64, 0.34, 0.13, 0.28, True,  False, 28.0, 1.26),
            ("blade_forcepike_vibro", 157, (0.48, 0.53, 0.60), (0.89, 0.93, 0.98), 0.72, 0.30, 0.13, 0.00, False, True,  36.0, 1.30),
            ("blade_axe_vibro",       163, (0.24, 0.25, 0.28), (0.84, 0.88, 0.92), 0.60, 0.44, 0.15, 0.32, False, True,  30.0, 1.28),
            # Cold-forged non-vibrating blades (anisotropic steel sheen ON, ultrasonic tremor/shimmer OFF!)
            ("blade_forged_steel",    173, (0.42, 0.44, 0.48), (0.83, 0.86, 0.90), 0.66, 0.37, 0.16, 0.12, False, False,  0.0, 1.12),
            ("blade_forged_dark",     181, (0.22, 0.23, 0.26), (0.80, 0.83, 0.88), 0.58, 0.44, 0.16, 0.42, False, False,  0.0, 1.15),
        ]
        for key, seed, s_rgb, b_rgb, f_dk, s_r, b_r, dam, gold, temp, hz, boost in blade_defs:
            alb, nrm, orm = _make_honed_blade_maps(S, seed, s_rgb, b_rgb, f_dk, s_r, b_r, dam, gold, temp)
            self._specs[key] = dict(
                albedo=alb,
                normal=nrm,
                orm=orm,
                extras={"pulse_hz": hz, "emissive_boost": boost},
            )

        # --- Machined Hilts, Guards, Emitter Housings & Grips (256x256, emissive_boost=0.0 -> zero blade shimmer!) ---
        S2 = 256
        y2, x2 = np.mgrid[0:S2, 0:S2].astype(np.float32) / S2
        n2 = fbm(S2, S2, 211, 5)
        b2h = brushed_noise(S2, S2, 223, horiz=True)
        b2v = brushed_noise(S2, S2, 227, horiz=False)
        mach_grooves = np.sin(y2 * math.tau * 20.0) * 0.5 + 0.5

        def _metal_spec(
            rgb: tuple[float, float, float],
            rough: float,
            metal: float,
            groove_w: float = 0.12,
            nrm_s: float = 2.0,
        ) -> dict:
            r, g, b = rgb
            var = (b2h - 0.5) * 0.14 + (n2 - 0.5) * 0.08 + (mach_grooves - 0.5) * groove_w * 0.35
            alb = np.clip(np.stack([r + var, g + var * 0.96, b + var * 0.92], axis=-1), 0.04, 0.95).astype(np.float32)
            h = np.clip(0.5 + 0.14 * b2h + 0.10 * n2 + groove_w * mach_grooves, 0.0, 1.0)
            orm = np.stack([
                np.clip(0.86 + 0.14 * n2 - groove_w * 0.35 * (1.0 - mach_grooves), 0.45, 1.0),
                np.clip(rough + (0.5 - b2h) * 0.14 + 0.06 * (1.0 - n2), 0.14, 0.72),
                np.full((S2, S2), metal, dtype=np.float32),
            ], axis=-1).astype(np.float32)
            return dict(
                albedo=alb,
                normal=height_to_normal(h, nrm_s),
                orm=orm,
                extras={"pulse_hz": 0.0, "emissive_boost": 0.0},
            )

        self._specs["hilt_gunmetal"] = _metal_spec((0.18, 0.20, 0.23), 0.34, 0.86, 0.14, 2.2)
        self._specs["hilt_steel"] = _metal_spec((0.54, 0.57, 0.62), 0.26, 0.92, 0.10, 1.9)
        self._specs["hilt_bronze"] = _metal_spec((0.62, 0.45, 0.22), 0.28, 0.90, 0.16, 2.2)
        self._specs["hilt_sith_bronze"] = _metal_spec((0.36, 0.20, 0.14), 0.32, 0.88, 0.18, 2.4)
        self._specs["hilt_echani_silver"] = _metal_spec((0.76, 0.79, 0.84), 0.20, 0.95, 0.08, 1.7)
        self._specs["hilt_copper"] = _metal_spec((0.66, 0.36, 0.20), 0.28, 0.90, 0.14, 2.1)

        # Weathered Peragus / Czerka industrial yellow-ochre housing (Plasma Torch & Vibrocutter)
        chip = np.clip((n2 - 0.62) * 3.8, 0.0, 1.0)
        stripe = (((x2 * 6.0 + y2 * 6.0) % 1.0) < 0.45).astype(np.float32) * ((y2 > 0.74) & (y2 < 0.90)).astype(np.float32)
        yr = (0.68 + 0.08 * b2h - 0.55 * stripe) * (1.0 - chip) + 0.46 * chip
        yg = (0.49 + 0.06 * b2h - 0.39 * stripe) * (1.0 - chip) + 0.48 * chip
        yb = (0.14 + 0.04 * b2h - 0.08 * stripe) * (1.0 - chip) + 0.52 * chip
        self._specs["hilt_industrial"] = dict(
            albedo=np.clip(np.stack([yr, yg, yb], axis=-1), 0.04, 0.95).astype(np.float32),
            normal=height_to_normal(np.clip(0.54 + 0.12 * b2h - 0.18 * chip, 0.0, 1.0), 2.3),
            orm=np.stack([
                np.clip(0.88 + 0.12 * n2, 0.50, 1.0),
                np.clip(0.46 - 0.22 * chip + 0.12 * (1.0 - b2h), 0.18, 0.78),
                np.clip(0.24 + 0.66 * chip, 0.12, 0.92),
            ], axis=-1).astype(np.float32),
            extras={"pulse_hz": 0.0, "emissive_boost": 0.0},
        )

        # Ribbed / Cross-Laced Leather & Rubber Grips
        def _grip_spec(rgb: tuple[float, float, float], rough: float, rib_freq: float, cross: bool = True) -> dict:
            r, g, b = rgb
            rib = np.sin(y2 * math.tau * rib_freq) * 0.5 + 0.5
            diag_wrap = np.sin((y2 * rib_freq + x2 * 3.0) * math.tau) * 0.5 + 0.5 if cross else rib
            seam = (diag_wrap < 0.14).astype(np.float32)
            pat = 0.55 * diag_wrap + 0.45 * n2 - 0.35 * seam
            alb = np.clip(np.stack([
                r + 0.07 * n2 - 0.05 * seam,
                g + 0.06 * n2 - 0.045 * seam,
                b + 0.06 * n2 - 0.04 * seam,
            ], axis=-1), 0.02, 0.90).astype(np.float32)
            orm = np.stack([
                np.clip(0.88 - 0.34 * seam + 0.10 * diag_wrap, 0.40, 1.0),
                np.clip(rough + 0.14 * (1.0 - n2) + 0.10 * seam, 0.48, 0.94),
                np.full((S2, S2), 0.02, dtype=np.float32),
            ], axis=-1).astype(np.float32)
            return dict(
                albedo=alb,
                normal=height_to_normal(np.clip(pat, 0.0, 1.0), 2.8),
                orm=orm,
                extras={"pulse_hz": 0.0, "emissive_boost": 0.0},
            )

        self._specs["grip_dark"] = _grip_spec((0.10, 0.11, 0.14), 0.66, 10.0, True)
        self._specs["grip_brown"] = _grip_spec((0.20, 0.12, 0.08), 0.64, 9.0, True)
        self._specs["grip_crimson"] = _grip_spec((0.22, 0.08, 0.08), 0.66, 10.0, True)
        self._specs["grip_echani"] = _grip_spec((0.52, 0.54, 0.58), 0.62, 12.0, True)
        self._specs["grip_rubber"] = _grip_spec((0.08, 0.085, 0.095), 0.78, 16.0, False)

        # Oiled Wroshyr / Hardwood Shaft (Axe, Warblade, Gaffi)
        grain_w = np.sin((x2 * 14.0 + fbm(S2, S2, 241, 4) * 3.8) * math.tau) * 0.5 + 0.5
        wood_h = np.clip(0.45 + 0.28 * grain_w + 0.18 * b2v, 0.0, 1.0)
        self._specs["wood_haft"] = dict(
            albedo=np.clip(np.stack([
                0.22 + 0.11 * grain_w + 0.05 * b2v,
                0.13 + 0.07 * grain_w + 0.03 * b2v,
                0.07 + 0.04 * grain_w + 0.02 * b2v,
            ], axis=-1), 0.03, 0.85).astype(np.float32),
            normal=height_to_normal(wood_h, 2.5),
            orm=np.stack([
                np.clip(0.84 + 0.16 * grain_w, 0.45, 1.0),
                np.clip(0.60 + 0.18 * (1.0 - grain_w), 0.44, 0.88),
                np.full((S2, S2), 0.02, dtype=np.float32),
            ], axis=-1).astype(np.float32),
            extras={"pulse_hz": 0.0, "emissive_boost": 0.0},
        )

        # Subtle Power-Cell Indicators & Plasma/Arc Emitter Cores (Bloom-Safe <= 0.70, Full PBR!)
        Sc = 64
        yc, xc = np.mgrid[0:Sc, 0:Sc].astype(np.float32) / Sc
        c_rib = 0.5 + 0.5 * np.sin(yc * math.tau * 8.0)
        c_cage = ((xc < 0.10) | (xc > 0.90) | (np.abs((yc * 4.0) % 1.0 - 0.5) > 0.42)).astype(np.float32)
        c_h = np.clip(0.40 + 0.18 * c_rib * (1.0 - c_cage) + 0.36 * c_cage, 0.0, 1.0)
        c_nrm = height_to_normal(c_h, 2.4)
        c_orm = np.stack([
            np.clip(0.94 - 0.20 * c_cage, 0.65, 1.0),
            np.clip(0.18 + 0.34 * c_cage + 0.08 * (1.0 - c_rib), 0.14, 0.64),
            np.clip(0.06 + 0.68 * c_cage, 0.04, 0.82),
        ], axis=-1).astype(np.float32)
        for k, rgb, st, hz in [
            ("cell_cyan",    (0.22, 0.74, 0.80), 0.70, 1.6),
            ("cell_amber",   (0.80, 0.54, 0.14), 0.70, 2.0),
            ("cell_crimson", (0.78, 0.20, 0.12), 0.70, 1.5),
            ("cell_violet",  (0.52, 0.42, 0.80), 0.70, 1.4),
            ("plasma_core",  (0.80, 0.48, 0.14), 0.70, 3.2),
        ]:
            glow_mod = (0.82 + 0.18 * c_rib) * (1.0 - 0.68 * c_cage)
            arr = np.clip(np.stack([
                rgb[0] * glow_mod + 0.18 * c_cage,
                rgb[1] * glow_mod + 0.19 * c_cage,
                rgb[2] * glow_mod + 0.21 * c_cage,
            ], axis=-1), 0.04, 0.80).astype(np.float32)
            self._specs[k] = dict(
                albedo=arr,
                normal=c_nrm,
                orm=c_orm,
                emissive_same_as_albedo=True,
                emissive_strength=st,
                extras={"pulse_hz": hz, "emissive_boost": 1.0},
            )

        # Translucent Crackling Electro-Arc Coil Sheath (Stun Baton & Force Pike, Bloom-Safe <= 0.70!)
        Sa = 128
        ya, xa = np.mgrid[0:Sa, 0:Sa].astype(np.float32) / Sa
        na1 = fbm(Sa, Sa, 307, 4)
        na2 = fbm(Sa, Sa, 313, 4)
        bolt1 = np.exp(-((np.sin((ya * 5.0 + xa * 2.0 + na1 * 1.8) * math.tau)) / 0.18) ** 2)
        bolt2 = np.exp(-((np.sin((ya * 8.0 - xa * 3.0 + na2 * 2.2) * math.tau)) / 0.20) ** 2)
        arc = np.clip(bolt1 * 0.72 + bolt2 * 0.62, 0.0, 1.0)
        arc_rgb = np.stack([0.16 + 0.56 * arc, 0.52 + 0.28 * arc, 0.74 + 0.06 * arc], axis=-1)
        arc_a = np.clip(0.14 + 0.64 * arc, 0.12, 0.80)[:, :, None].astype(np.float32)
        arc_h = np.clip(0.35 + 0.52 * arc + 0.10 * na1, 0.0, 1.0)
        arc_orm = np.stack([
            np.clip(0.84 + 0.16 * arc, 0.68, 1.0),
            np.clip(0.14 + 0.34 * (1.0 - arc), 0.12, 0.56),
            np.clip(0.04 + 0.28 * arc, 0.02, 0.38),
        ], axis=-1).astype(np.float32)
        self._specs["stun_arc"] = dict(
            albedo=np.concatenate([np.clip(arc_rgb, 0.0, 0.80), arc_a], axis=-1),
            normal=height_to_normal(arc_h, 2.2),
            orm=arc_orm,
            emissive_same_as_albedo=True,
            emissive_strength=0.70,
            alpha_mode="BLEND",
            double_sided=True,
            extras={"uv_scroll": [0.15, 0.85], "pulse_hz": 3.4, "emissive_boost": 1.0},
        )


# ---------------------------------------------------------------------------
# 2. Precision Watertight BMesh Weapon Geometry Builders
# ---------------------------------------------------------------------------

def _finalize_mesh_object(
    name: str,
    bm: bmesh.types.BMesh,
    mat: bpy.types.Material,
    sharp_deg: float = 36.0,
    box_uv_scale: float | None = None,
    smooth: bool = True,
) -> bpy.types.Object:
    """Triangulates, enforces outward normals & crisp hard-edge splitting, and returns a Blender Object."""
    bmesh.ops.recalc_face_normals(bm, faces=bm.faces)
    if box_uv_scale is not None:
        auto_box_uv(bm, scale=box_uv_scale)
    else:
        ensure_positive_uvs(bm)

    # Split sharp edges (> sharp_deg) before triangulation so bevel ridges, spines, and machined
    # chamfers render razor-crisp in wgpu without puffy smooth-shading distortion!
    if smooth and sharp_deg < 179.0:
        thresh = math.radians(sharp_deg)
        sharp_edges = [
            e for e in bm.edges
            if len(e.link_faces) == 2 and e.calc_face_angle(0.0) > thresh
        ]
        if sharp_edges:
            bmesh.ops.split_edges(bm, edges=sharp_edges)

    bmesh.ops.triangulate(bm, faces=bm.faces, quad_method="BEAUTY", ngon_method="BEAUTY")

    mesh = bpy.data.meshes.new(name)
    bm.to_mesh(mesh)
    bm.free()
    if smooth:
        mesh.polygons.foreach_set("use_smooth", [True] * len(mesh.polygons))
    else:
        mesh.polygons.foreach_set("use_smooth", [False] * len(mesh.polygons))
    mesh.update()
    mesh.materials.append(mat)
    obj = bpy.data.objects.new(name, mesh)
    bpy.context.scene.collection.objects.link(obj)
    return obj


def _add_chamfered_box(
    bm: bmesh.types.BMesh,
    center: tuple[float, float, float],
    size: tuple[float, float, float],
    bevel: float = 0.002,
    rot_euler: tuple[float, float, float] = (0.0, 0.0, 0.0),
) -> None:
    sub = bmesh.new()
    bmesh.ops.create_cube(sub, size=1.0)
    bmesh.ops.scale(sub, vec=Vector(size), verts=sub.verts)
    if bevel > 1e-5:
        b = min(bevel, min(size) * 0.32)
        bmesh.ops.bevel(sub, geom=list(sub.edges), offset=b, segments=1, affect="EDGES", clamp_overlap=True)
    mat = Matrix.Translation(Vector(center)) @ Euler(rot_euler, "XYZ").to_matrix().to_4x4()
    bmesh.ops.transform(sub, matrix=mat, verts=sub.verts)
    bmesh.ops.recalc_face_normals(sub, faces=sub.faces)
    auto_box_uv(sub, scale=5.0)
    _merge_bm(bm, sub)
    sub.free()


def _merge_bm(dst: bmesh.types.BMesh, src: bmesh.types.BMesh) -> None:
    uv_src = src.loops.layers.uv.active
    uv_dst = dst.loops.layers.uv.verify()
    vmap = {v: dst.verts.new(v.co) for v in src.verts}
    for f in src.faces:
        try:
            nf = dst.faces.new([vmap[v] for v in f.verts])
            if uv_src is not None:
                for dl, sl in zip(nf.loops, f.loops):
                    dl[uv_dst].uv = sl[uv_src].uv
        except ValueError:
            pass


def _add_lathed_profile(
    bm: bmesh.types.BMesh,
    rings: list[tuple[float, float, float]],
    segs: int = 16,
    offset: tuple[float, float, float] = (0.0, 0.0, 0.0),
    uv_v_scale: float = 4.0,
    cap_bottom: bool = True,
    cap_top: bool = True,
) -> None:
    """
    Watertight lathed elliptic profile along Z: rings = [(z, rx, ry), ...].
    Uses clean cylindrical UVs (u around circumference, v along Z) with outward normals.
    """
    sub = bmesh.new()
    uv_layer = sub.loops.layers.uv.verify()
    ox, oy, oz = offset
    ring_verts: list[list[bmesh.types.BMVert]] = []
    z0 = rings[0][0]
    for z, rx, ry in rings:
        row = []
        for i in range(segs):
            a = (i / segs) * math.tau
            row.append(sub.verts.new(Vector((ox + rx * math.cos(a), oy + ry * math.sin(a), oz + z))))
        ring_verts.append(row)

    for r in range(len(rings) - 1):
        v0 = (rings[r][0] - z0) * uv_v_scale
        v1 = (rings[r + 1][0] - z0) * uv_v_scale
        for i in range(segs):
            ni = (i + 1) % segs
            u0 = i / segs
            u1 = (i + 1) / segs
            f = sub.faces.new([ring_verts[r][i], ring_verts[r][ni], ring_verts[r + 1][ni], ring_verts[r + 1][i]])
            uvs = [(u0, v0), (u1, v0), (u1, v1), (u0, v1)]
            for lp, uv in zip(f.loops, uvs):
                lp[uv_layer].uv = uv

    if cap_bottom and rings[0][1] > 1e-5:
        c = sub.verts.new(Vector((ox, oy, oz + rings[0][0])))
        for i in range(segs):
            ni = (i + 1) % segs
            f = sub.faces.new([c, ring_verts[0][ni], ring_verts[0][i]])
            for lp in f.loops:
                lp[uv_layer].uv = (0.5 + (lp.vert.co.x - ox) * 8.0, 0.5 + (lp.vert.co.y - oy) * 8.0)
    if cap_top and rings[-1][1] > 1e-5:
        c = sub.verts.new(Vector((ox, oy, oz + rings[-1][0])))
        for i in range(segs):
            ni = (i + 1) % segs
            f = sub.faces.new([c, ring_verts[-1][i], ring_verts[-1][ni]])
            for lp in f.loops:
                lp[uv_layer].uv = (0.5 + (lp.vert.co.x - ox) * 8.0, 0.5 + (lp.vert.co.y - oy) * 8.0)

    bmesh.ops.recalc_face_normals(sub, faces=sub.faces)
    ensure_positive_uvs(sub)
    _merge_bm(bm, sub)
    sub.free()


def build_swept_blade_bm(
    stations: list[tuple[float, float, float, float, float]],
    fuller_depth: float = 0.36,
    serrations: list[tuple[float, float, float]] | None = None,
    mirror_z: bool = False,
) -> bmesh.types.BMesh:
    """
    Precision 10-point hollow-ground single-edged razor blade loft.
      stations: list of (z, y_spine, y_edge, half_thick_spine, half_thick_ridge)
        - y_edge > y_spine (+Y is the razor cutting edge, -Y is the chamfered spine!).
        - Last station converges cleanly into a needle-sharp welded point!
      UV layout: u = 0.0 at spine -> 0.33 fuller -> 0.56 shinogi ridge -> 1.0 razor cutting edge!
                 v = 0.0 at hilt -> 1.0 at tip.
      If mirror_z=True: rotates 180 deg around X so blade extends along -Z with -Y cutting edge
      (matching KOTOR II double-blade 180-deg rotational symmetry!).
    """
    bm = bmesh.new()
    uv_layer = bm.loops.layers.uv.verify()
    z_start = stations[0][0]
    z_end = stations[-1][0]
    z_span = max(abs(z_end - z_start), 1e-4)

    # Cross-section U coordinates matching `_make_honed_blade_maps`:
    # 10 vertices per ring going CCW around X-Y cross-section (viewed from +Z looking down -Z):
    #  0: (-t_sp_top, y_sp)        [spine chamfer left]   u=0.00
    #  1: (-t_flat,   y_fl_back)   [fuller back left]     u=0.18
    #  2: (-t_fuller, y_fl_mid)    [fuller trough left]   u=0.33
    #  3: (-t_ridge,  y_ridge)     [shinogi ridge left]   u=0.56
    #  4: (-t_bmid,   y_bmid)      [hollow bevel left]    u=0.78
    #  5: ( 0.0,      y_edge)      [RAZOR EDGE]           u=1.00
    #  6: (+t_bmid,   y_bmid)      [hollow bevel right]   u=0.78
    #  7: (+t_ridge,  y_ridge)     [shinogi ridge right]  u=0.56
    #  8: (+t_fuller, y_fl_mid)    [fuller trough right]  u=0.33
    #  9: (+t_flat,   y_fl_back)   [fuller back right]    u=0.18
    # 10: (+t_sp_top, y_sp)        [spine chamfer right]  u=0.00
    u_coords = [0.00, 0.18, 0.33, 0.56, 0.78, 1.00, 0.78, 0.56, 0.33, 0.18, 0.00]
    n_ring = len(u_coords)

    rings: list[list[bmesh.types.BMVert]] = []
    vs_list: list[float] = []

    for idx, (z, y_sp, y_ed, t_sp, t_rg) in enumerate(stations[:-1]):
        v_coord = (z - z_start) / z_span
        vs_list.append(v_coord)
        w = max(y_ed - y_sp, 0.002)
        # Fade fuller out smoothly near ricasso and tip
        f_env = math.sin(min(max((v_coord - 0.04) / 0.80, 0.0), 1.0) * math.pi)
        t_sp_c = t_sp * 0.72
        t_fl = max(t_sp, t_rg * 0.96)
        t_ful = max(t_fl * (1.0 - fuller_depth * f_env), 0.0014)
        t_bmid = t_rg * 0.38  # Concave hollow-grind!

        y_fl_b = y_sp + w * 0.18
        y_fl_m = y_sp + w * 0.34
        y_rg = y_sp + w * 0.56
        y_bm = y_sp + w * 0.79

        pts = [
            (-t_sp_c, y_sp),
            (-t_fl,   y_fl_b),
            (-t_ful,  y_fl_m),
            (-t_rg,   y_rg),
            (-t_bmid, y_bm),
            (0.0,     y_ed),
            (+t_bmid, y_bm),
            (+t_rg,   y_rg),
            (+t_ful,  y_fl_m),
            (+t_fl,   y_fl_b),
            (+t_sp_c, y_sp),
        ]
        # Optional spine notches / back serrations
        if serrations:
            for sz, sw, sd in serrations:
                if abs(z - sz) < sw:
                    dent = (1.0 - abs(z - sz) / sw) * sd
                    pts[0] = (pts[0][0], pts[0][1] + dent)
                    pts[10] = (pts[10][0], pts[10][1] + dent)

        row = [bm.verts.new(Vector((px, py, z))) for px, py in pts]
        rings.append(row)

    # Tip apex vertex (razor-sharp point!)
    z_tip, y_sp_t, y_ed_t, _, _ = stations[-1]
    tip_y = 0.5 * (y_sp_t + y_ed_t)
    tip_v = bm.verts.new(Vector((0.0, tip_y, z_tip)))

    # Loft body quads
    for r in range(len(rings) - 1):
        v0, v1 = vs_list[r], vs_list[r + 1]
        for i in range(n_ring):
            ni = (i + 1) % n_ring
            f = bm.faces.new([rings[r][i], rings[r][ni], rings[r + 1][ni], rings[r + 1][i]])
            u0, u1 = u_coords[i], u_coords[ni]
            # Keep spine back-face U clean (0.00..0.04)
            if i == n_ring - 1:
                u0, u1 = 0.00, 0.04
            for lp, uv in zip(f.loops, [(u0, v0), (u1, v0), (u1, v1), (u0, v1)]):
                lp[uv_layer].uv = uv

    # Close base cap cleanly with non-degenerate planar UVs (0 degenerate UVs!)
    base_c = bm.verts.new(Vector((0.0, 0.5 * (stations[0][1] + stations[0][2]), z_start)))
    for i in range(n_ring):
        ni = (i + 1) % n_ring
        f = bm.faces.new([base_c, rings[0][ni], rings[0][i]])
        for lp in f.loops:
            co = lp.vert.co
            lp[uv_layer].uv = (0.15 + co.x * 4.0, 0.02 + co.y * 2.0)

    # Close razor tip fan into apex
    last_r = rings[-1]
    v_last = vs_list[-1]
    for i in range(n_ring):
        ni = (i + 1) % n_ring
        f = bm.faces.new([last_r[i], last_r[ni], tip_v])
        u0, u1 = u_coords[i], u_coords[ni]
        if i == n_ring - 1:
            u0, u1 = 0.00, 0.04
        for lp, uv in zip(f.loops, [(u0, v_last), (u1, v_last), (0.88, 1.0)]):
            lp[uv_layer].uv = uv

    if mirror_z:
        # 180 deg around X flips +Z -> -Z and +Y -> -Y (opposing cutting edges, det=+1!)
        bmesh.ops.transform(bm, matrix=Matrix.Rotation(math.pi, 4, "X"), verts=bm.verts)

    bmesh.ops.recalc_face_normals(bm, faces=bm.faces)
    ensure_positive_uvs(bm)
    return bm


def build_crescent_axe_blade_bm(
    z_bot: float,
    z_top: float,
    y_socket: float,
    y_belly: float,
    t_socket: float = 0.015,
    t_ridge: float = 0.010,
    n_arc: int = 16,
) -> bmesh.types.BMesh:
    """
    True sweeping hollow-ground Gamorrean crescent axe head extending toward +Y (cutting edge)
    with razor-sharp arc edge, deep bevel shoulder, and concave forged cheek flats!
    UV u: 0.0 at iron socket -> 0.56 bevel shoulder -> 1.0 razor crescent edge.
    """
    bm = bmesh.new()
    uv_layer = bm.loops.layers.uv.verify()
    z_mid = 0.5 * (z_bot + z_top)
    z_half = 0.5 * (z_top - z_bot)

    # Build radial columns from socket (col 0) -> cheek recess (col 1) -> bevel shoulder (col 2) -> mid-bevel (col 3) -> razor edge (col 4)
    u_cols = [0.02, 0.30, 0.56, 0.80, 1.00]
    left_grid: list[list[bmesh.types.BMVert]] = []
    right_grid: list[list[bmesh.types.BMVert]] = []
    edge_verts: list[bmesh.types.BMVert] = []

    for i in range(n_arc + 1):
        s = (i / n_arc) * 2.0 - 1.0  # -1 at bottom horn .. +1 at top horn
        # Sweeping crescent curve: flares wider at top and bottom horns, deep belly in center
        arc_bulge = math.cos(s * math.pi * 0.44)
        horn_flare = 0.72 + 0.28 * arc_bulge
        y_ed = y_socket + (y_belly - y_socket) * horn_flare
        # Socket spans a narrower Z height than the sweeping blade horns!
        z_sock = z_mid + s * (z_half * 0.48)
        z_edge = z_mid + s * z_half + (0.018 * s * s)  # slightly upswept top horn

        l_row, r_row = [], []
        for col, u in enumerate(u_cols[:-1]):
            y = y_socket + (y_ed - y_socket) * u
            z = z_sock + (z_edge - z_sock) * (u ** 1.15)
            # Thickness profile: thick socket -> concave hollow cheek -> crisp bevel shoulder -> thin hollow bevel
            if col == 0:
                tx = t_socket
            elif col == 1:
                tx = t_socket * 0.56  # forged fuller concavity
            elif col == 2:
                tx = t_ridge
            else:
                tx = t_ridge * 0.36   # hollow-ground bevel!
            l_row.append(bm.verts.new(Vector((-tx, y, z))))
            r_row.append(bm.verts.new(Vector((+tx, y, z))))
        left_grid.append(l_row)
        right_grid.append(r_row)
        edge_verts.append(bm.verts.new(Vector((0.0, y_ed, z_edge))))

    # Stitch cheek faces (left & right) + bevel to razor edge
    for i in range(n_arc):
        v0, v1 = i / n_arc, (i + 1) / n_arc
        for c in range(3):
            u0, u1 = u_cols[c], u_cols[c + 1]
            fl = bm.faces.new([left_grid[i][c], left_grid[i + 1][c], left_grid[i + 1][c + 1], left_grid[i][c + 1]])
            for lp, uv in zip(fl.loops, [(u0, v0), (u0, v1), (u1, v1), (u1, v0)]):
                lp[uv_layer].uv = uv
            fr = bm.faces.new([right_grid[i][c], right_grid[i][c + 1], right_grid[i + 1][c + 1], right_grid[i + 1][c]])
            for lp, uv in zip(fr.loops, [(u0, v0), (u1, v0), (u1, v1), (u0, v1)]):
                lp[uv_layer].uv = uv
        # Final bevel strip meeting at razor edge
        fl = bm.faces.new([left_grid[i][3], left_grid[i + 1][3], edge_verts[i + 1], edge_verts[i]])
        for lp, uv in zip(fl.loops, [(0.80, v0), (0.80, v1), (1.00, v1), (1.00, v0)]):
            lp[uv_layer].uv = uv
        fr = bm.faces.new([right_grid[i][3], edge_verts[i], edge_verts[i + 1], right_grid[i + 1][3]])
        for lp, uv in zip(fr.loops, [(0.80, v0), (1.00, v0), (1.00, v1), (0.80, v1)]):
            lp[uv_layer].uv = uv
        # Socket rear back strip
        fb = bm.faces.new([right_grid[i][0], right_grid[i + 1][0], left_grid[i + 1][0], left_grid[i][0]])
        for lp, uv in zip(fb.loops, [(0.02, v0), (0.02, v1), (0.06, v1), (0.06, v0)]):
            lp[uv_layer].uv = uv

    # Close bottom (i=0) and top (i=n_arc) horn caps cleanly (watertight manifold, non-degenerate UVs!)
    for idx, rev in ((0, False), (n_arc, True)):
        for c in range(3):
            verts = [left_grid[idx][c], left_grid[idx][c + 1], right_grid[idx][c + 1], right_grid[idx][c]]
            if rev:
                verts.reverse()
            f = bm.faces.new(verts)
            for lp in f.loops:
                co = lp.vert.co
                lp[uv_layer].uv = (0.5 + co.x * 8.0, 0.1 + co.y * 4.0)
        verts_t = [left_grid[idx][3], edge_verts[idx], right_grid[idx][3]]
        if rev:
            verts_t.reverse()
        ft = bm.faces.new(verts_t)
        for lp in ft.loops:
            co = lp.vert.co
            lp[uv_layer].uv = (0.85 + co.x * 8.0, 0.1 + co.y * 4.0)

    bmesh.ops.recalc_face_normals(bm, faces=bm.faces)
    ensure_positive_uvs(bm)
    return bm


def _add_grip_assembly(
    grip_bm: bmesh.types.BMesh,
    hw_bm: bmesh.types.BMesh,
    z_pommel: float,
    z_guard: float,
    r_grip: float = 0.0145,
    guard_y_pos: float = 0.065,
    guard_y_neg: float = -0.065,
    guard_thick: float = 0.018,
    guard_style: str = "tactical",
    pommel_spike: bool = False,
) -> None:
    """Builds ergonomic ribbed grip, machined pommel, and faceted crossguard along ±Y."""
    # Ergonomic slightly oval grip (thicker along Y than X, fits human hand naturally!)
    z_g0 = z_pommel + 0.032
    z_g1 = z_guard - 0.012
    grip_rings = []
    n_ribs = max(5, int((z_g1 - z_g0) / 0.024))
    for i in range(n_ribs * 2 + 1):
        t = i / (n_ribs * 2)
        z = z_g0 + t * (z_g1 - z_g0)
        swell = 1.0 + 0.08 * math.sin(t * math.pi)
        rib = 1.04 if (i % 2 == 1) else 0.96
        grip_rings.append((z, r_grip * 0.88 * swell * rib, r_grip * 1.12 * swell * rib))
    _add_lathed_profile(grip_bm, grip_rings, segs=16, uv_v_scale=5.5)

    # Machined Pommel Cap + Collar Ring
    pom_rings = [
        (z_pommel, 0.002 if pommel_spike else r_grip * 0.68, 0.002 if pommel_spike else r_grip * 0.78),
        (z_pommel + 0.012, r_grip * 1.18, r_grip * 1.32),
        (z_pommel + 0.024, r_grip * 1.24, r_grip * 1.38),
        (z_g0 + 0.004, r_grip * 1.05, r_grip * 1.20),
    ]
    _add_lathed_profile(hw_bm, pom_rings, segs=12, uv_v_scale=6.0)

    # Upper ferrule collar under guard
    fer_rings = [
        (z_g1 - 0.004, r_grip * 1.08, r_grip * 1.24),
        (z_guard - 0.002, r_grip * 1.22, r_grip * 1.42),
    ]
    _add_lathed_profile(hw_bm, fer_rings, segs=12, uv_v_scale=6.0)

    # Faceted Crossguard (wings extend strictly along ±Y!)
    gw = guard_y_pos - guard_y_neg
    gy_c = 0.5 * (guard_y_pos + guard_y_neg)
    _add_chamfered_box(hw_bm, (0.0, gy_c, z_guard), (guard_thick, gw * 0.62, 0.017), bevel=0.003)

    if guard_style == "tactical":
        # Swept beveled forward & rear quillions
        _add_chamfered_box(hw_bm, (0.0, guard_y_pos * 0.72, z_guard + 0.007), (guard_thick * 0.76, guard_y_pos * 0.60, 0.011), bevel=0.0025, rot_euler=(0.24, 0.0, 0.0))
        _add_chamfered_box(hw_bm, (0.0, guard_y_neg * 0.72, z_guard + 0.005), (guard_thick * 0.76, abs(guard_y_neg) * 0.60, 0.011), bevel=0.0025, rot_euler=(-0.20, 0.0, 0.0))
    elif guard_style == "sith":
        # Menacing forward-swept angular Sith fangs
        _add_chamfered_box(hw_bm, (0.0, guard_y_pos * 0.74, z_guard + 0.022), (guard_thick * 0.80, guard_y_pos * 0.68, 0.013), bevel=0.002, rot_euler=(0.55, 0.0, 0.0))
        _add_chamfered_box(hw_bm, (0.0, guard_y_neg * 0.74, z_guard + 0.018), (guard_thick * 0.80, abs(guard_y_neg) * 0.68, 0.013), bevel=0.002, rot_euler=(-0.48, 0.0, 0.0))
    elif guard_style == "echani":
        # Sleek swept silver aerodynamic wing guard
        _add_chamfered_box(hw_bm, (0.0, guard_y_pos * 0.70, z_guard + 0.008), (guard_thick * 0.66, guard_y_pos * 0.62, 0.009), bevel=0.0025, rot_euler=(0.30, 0.0, 0.0))
        _add_chamfered_box(hw_bm, (0.0, guard_y_neg * 0.68, z_guard - 0.004), (guard_thick * 0.66, abs(guard_y_neg) * 0.56, 0.009), bevel=0.0025, rot_euler=(0.22, 0.0, 0.0))
    elif guard_style == "industrial":
        # Heavy bolted Peragus mining hand-shield + knuckle collar
        _add_chamfered_box(hw_bm, (0.0, gy_c, z_guard + 0.004), (guard_thick * 1.15, gw * 0.92, 0.020), bevel=0.003)
        _add_chamfered_box(hw_bm, (0.0, guard_y_pos * 0.86, z_guard - 0.024), (guard_thick * 0.62, 0.012, 0.048), bevel=0.002)


def _add_vibro_emitter_housing(
    shroud_bm: bmesh.types.BMesh,
    chassis_bm: bmesh.types.BMesh,
    cell_bm: bmesh.types.BMesh,
    z_base: float,
    z_top: float,
    y_spine: float,
    thickness: float = 0.014,
    mirror_z: bool = False,
    industrial: bool = False,
) -> None:
    """
    Star Wars 3951 BBY ultrasonic vibro-generator shroud climbing the lower spine/ricasso:
      - Armored stepped bronze/gunmetal spine housing (-Y side)
      - Twin acoustic tuning-fork stabilizer tines straddling the blade flats (±X)
      - Exposed cylindrical micro-power-cell chamber + recessed glowing harmonic diode slit!
    """
    h = z_top - z_base
    s_bm, c_bm, e_bm = bmesh.new(), bmesh.new(), bmesh.new()

    # Main stepped ultrasonic housing spine block
    _add_chamfered_box(s_bm, (0.0, y_spine + 0.008, z_base + h * 0.36), (thickness * 1.45, 0.032, h * 0.72), bevel=0.003)
    # Upper tapered acoustic shroud climbing the blade spine
    _add_chamfered_box(s_bm, (0.0, y_spine + 0.003, z_base + h * 0.76), (thickness * 1.05, 0.020, h * 0.46), bevel=0.0025, rot_euler=(-0.05, 0.0, 0.0))

    # Twin ultrasonic emitter forks straddling ±X blade flats (iconically locks the blade!)
    for sx in (-1.0, 1.0):
        _add_chamfered_box(
            c_bm,
            (sx * (thickness * 0.62), y_spine + 0.020, z_base + h * 0.44),
            (0.0045, 0.012, h * 0.62),
            bevel=0.0012,
        )
        # Micro cooling louvers / ribs on the emitter body
        for k in range(3):
            zk = z_base + h * (0.20 + k * 0.14)
            _add_chamfered_box(
                c_bm,
                (sx * (thickness * 0.78), y_spine + 0.005, zk),
                (0.0035, 0.022, 0.007),
                bevel=0.001,
            )

    # Exposed ultrasonic power-cell cylinder on spine side (-Y)
    _add_lathed_profile(
        c_bm,
        [
            (z_base + 0.014, 0.0075, 0.0075),
            (z_base + 0.020, 0.0092, 0.0092),
            (z_base + h * 0.42, 0.0092, 0.0092),
            (z_base + h * 0.46, 0.0070, 0.0070),
        ],
        segs=10,
        offset=(0.0, y_spine - 0.010, 0.0),
    )

    if industrial:
        # Heavy copper induction coil rings for Peragus Vibrocutter
        for k in range(4):
            zk = z_base + h * (0.14 + k * 0.12)
            _add_chamfered_box(c_bm, (0.0, y_spine + 0.006, zk), (thickness * 1.72, 0.036, 0.008), bevel=0.0018)

    # Subtle glowing ultrasonic charge-cell indicator slits on BOTH ±X sides (honoring vanilla VSS_SlP!)
    for sx in (-1.0, 1.0):
        _add_chamfered_box(
            e_bm,
            (sx * (thickness * 0.76), y_spine + 0.014, z_base + h * 0.18),
            (0.0022, 0.007, min(0.036, h * 0.24)),
            bevel=0.0005,
        )

    if mirror_z:
        rot = Matrix.Rotation(math.pi, 4, "X")
        for sub in (s_bm, c_bm, e_bm):
            bmesh.ops.transform(sub, matrix=rot, verts=sub.verts)

    _merge_bm(shroud_bm, s_bm); s_bm.free()
    _merge_bm(chassis_bm, c_bm); c_bm.free()
    _merge_bm(cell_bm, e_bm); e_bm.free()


# ---------------------------------------------------------------------------
# 3. Hero Weapon Builders (Exact Vanilla KOTOR II Dimensions & Origins!)
# ---------------------------------------------------------------------------

def _build_single_vibroblade(
    cache: WeaponMaterialCache,
    blade_mat: str,
    shroud_mat: str,
    chassis_mat: str,
    grip_mat: str,
    cell_mat: str,
    guard_style: str = "tactical",
    industrial: bool = False,
    serrated: bool = False,
    wider_cutter: bool = False,
    pommel_spike: bool = False,
) -> list[bpy.types.Object]:
    """Vibroblade family (`w_vbroshort_001..004`): Z=[-0.168, +0.884], grip@(0,0,0), +Y cutting edge."""
    w_scale = 1.18 if wider_cutter else 1.0
    stations = [
        (0.075, -0.020 * w_scale, 0.022 * w_scale, 0.0068, 0.0064),
        (0.220, -0.020 * w_scale, 0.023 * w_scale, 0.0066, 0.0062),
        (0.450, -0.019 * w_scale, 0.023 * w_scale, 0.0060, 0.0056),
        (0.680, -0.020 * w_scale, 0.021 * w_scale, 0.0052, 0.0048),
        (0.790, -0.022 * w_scale, 0.014 * w_scale, 0.0042, 0.0038),
        (0.855, -0.024 * w_scale, 0.002,           0.0026, 0.0022),
        (0.884, -0.025,           -0.021,          0.0005, 0.0005),
    ]
    serr = [(0.56, 0.016, 0.005), (0.62, 0.016, 0.005), (0.68, 0.016, 0.005)] if serrated else None
    blade_bm = build_swept_blade_bm(stations, fuller_depth=0.40, serrations=serr)

    grip_bm, hw_bm, ch_bm, cell_bm = bmesh.new(), bmesh.new(), bmesh.new(), bmesh.new()
    _add_grip_assembly(
        grip_bm, hw_bm,
        z_pommel=-0.168, z_guard=0.074, r_grip=0.0142,
        guard_y_pos=0.072, guard_y_neg=-0.068, guard_thick=0.019,
        guard_style=guard_style, pommel_spike=pommel_spike,
    )
    _add_vibro_emitter_housing(
        hw_bm, ch_bm, cell_bm,
        z_base=0.082, z_top=0.285 if not industrial else 0.315,
        y_spine=-0.020 * w_scale, thickness=0.0135, industrial=industrial,
    )
    return [
        _finalize_mesh_object("blade", blade_bm, cache.get(blade_mat), sharp_deg=34.0),
        _finalize_mesh_object("grip", grip_bm, cache.get(grip_mat), sharp_deg=45.0),
        _finalize_mesh_object("guard_shroud", hw_bm, cache.get(shroud_mat), sharp_deg=38.0),
        _finalize_mesh_object("emitter_chassis", ch_bm, cache.get(chassis_mat), sharp_deg=38.0),
        _finalize_mesh_object("power_cell", cell_bm, cache.get(cell_mat), sharp_deg=45.0),
    ]


def _build_single_vibrosword(
    cache: WeaponMaterialCache,
    blade_mat: str,
    shroud_mat: str,
    chassis_mat: str,
    grip_mat: str,
    cell_mat: str,
    guard_style: str = "tactical",
    serrated: bool = False,
    pommel_spike: bool = False,
    ancient_offset: bool = False,
) -> list[bpy.types.Object]:
    """Vibrosword family (`w_vbroswrd_001..006`): Z=[-0.239, +1.050] (`006`: [-0.279, +1.010]), +Y razor edge."""
    z_shift = -0.040 if ancient_offset else 0.0
    y_shift = -0.026 if ancient_offset else 0.0
    stations = [
        (0.078 + z_shift, -0.025 + y_shift, 0.029 + y_shift, 0.0074, 0.0070),
        (0.280 + z_shift, -0.025 + y_shift, 0.030 + y_shift, 0.0072, 0.0068),
        (0.520 + z_shift, -0.025 + y_shift, 0.030 + y_shift, 0.0066, 0.0062),
        (0.760 + z_shift, -0.028 + y_shift, 0.028 + y_shift, 0.0058, 0.0054),
        (0.910 + z_shift, -0.038 + y_shift, 0.018 + y_shift, 0.0044, 0.0040),
        (1.000 + z_shift, -0.052 + y_shift, -0.004 + y_shift, 0.0026, 0.0022),
        (1.050 + z_shift, -0.064 + y_shift, -0.058 + y_shift, 0.0005, 0.0005),
    ]
    serr = [(0.62, 0.018, 0.0065), (0.69, 0.018, 0.0065), (0.76, 0.018, 0.0065)] if serrated else None
    blade_bm = build_swept_blade_bm(stations, fuller_depth=0.42, serrations=serr)

    grip_bm, hw_bm, ch_bm, cell_bm = bmesh.new(), bmesh.new(), bmesh.new(), bmesh.new()
    _add_grip_assembly(
        grip_bm, hw_bm,
        z_pommel=-0.239 + z_shift, z_guard=0.076 + z_shift, r_grip=0.0150,
        guard_y_pos=0.084 + y_shift, guard_y_neg=-0.084 + y_shift, guard_thick=0.020,
        guard_style=guard_style, pommel_spike=pommel_spike,
    )
    # Iconic KOTOR II vibrosword elongated ultrasonic spine shroud climbing Z=0.085..0.44!
    _add_vibro_emitter_housing(
        hw_bm, ch_bm, cell_bm,
        z_base=0.084 + z_shift, z_top=0.440 + z_shift,
        y_spine=-0.025 + y_shift, thickness=0.0145,
    )
    return [
        _finalize_mesh_object("blade", blade_bm, cache.get(blade_mat), sharp_deg=34.0),
        _finalize_mesh_object("grip", grip_bm, cache.get(grip_mat), sharp_deg=45.0),
        _finalize_mesh_object("guard_shroud", hw_bm, cache.get(shroud_mat), sharp_deg=38.0),
        _finalize_mesh_object("emitter_chassis", ch_bm, cache.get(chassis_mat), sharp_deg=38.0),
        _finalize_mesh_object("power_cell", cell_bm, cache.get(cell_mat), sharp_deg=45.0),
    ]


def _build_vibro_double_blade(
    cache: WeaponMaterialCache,
    blade_mat: str,
    shroud_mat: str,
    chassis_mat: str,
    grip_mat: str,
    cell_mat: str,
    narrow_spear: bool = False,
    broad_cleaver: bool = False,
    serrated: bool = False,
) -> list[bpy.types.Object]:
    """Vibro Double-Blade family (`w_vbrdblswd_001..004`): Z=[-0.987, +1.313], twin opposing blades."""
    ws = 0.80 if narrow_spear else (1.28 if broad_cleaver else 1.0)
    upper_st = [
        (0.320, -0.021 * ws, 0.025 * ws, 0.0070, 0.0066),
        (0.560, -0.021 * ws, 0.026 * ws, 0.0068, 0.0064),
        (0.880, -0.022 * ws, 0.026 * ws, 0.0060, 0.0056),
        (1.120, -0.028 * ws, 0.018 * ws, 0.0044, 0.0040),
        (1.255, -0.036 * ws, 0.000,      0.0024, 0.0020),
        (1.313, -0.041 * ws, -0.036 * ws, 0.0005, 0.0005),
    ]
    # Lower blade spans -0.22..-0.987 (authored along +Z then rotated 180 deg around X!)
    lower_st = [
        (0.220, -0.021 * ws, 0.025 * ws, 0.0070, 0.0066),
        (0.460, -0.021 * ws, 0.026 * ws, 0.0066, 0.0062),
        (0.720, -0.023 * ws, 0.024 * ws, 0.0056, 0.0052),
        (0.890, -0.030 * ws, 0.014 * ws, 0.0040, 0.0036),
        (0.987, -0.038 * ws, -0.033 * ws, 0.0005, 0.0005),
    ]
    serr_u = [(0.86, 0.018, 0.0055), (0.94, 0.018, 0.0055)] if serrated else None
    serr_l = [(0.68, 0.016, 0.0050), (0.75, 0.016, 0.0050)] if serrated else None
    blade_bm = build_swept_blade_bm(upper_st, fuller_depth=0.40, serrations=serr_u, mirror_z=False)
    low_bm = build_swept_blade_bm(lower_st, fuller_depth=0.40, serrations=serr_l, mirror_z=True)
    _merge_bm(blade_bm, low_bm); low_bm.free()

    # Central double-hand ribbed grip shaft (Z=-0.22..+0.32, centered over grip origin 0!)
    grip_bm, hw_bm, ch_bm, cell_bm = bmesh.new(), bmesh.new(), bmesh.new(), bmesh.new()
    grip_rings = []
    for i in range(25):
        t = i / 24.0
        z = -0.215 + t * 0.530
        rib = 1.05 if (i % 2 == 1) else 0.95
        grip_rings.append((z, 0.0142 * rib, 0.0162 * rib))
    _add_lathed_profile(grip_bm, grip_rings, segs=16, uv_v_scale=7.0)

    # Twin reinforced emitter collars + ultrasonic shrouds at BOTH ends!
    for z_col in (0.315, -0.215):
        _add_chamfered_box(hw_bm, (0.0, 0.0, z_col), (0.024, 0.072, 0.024), bevel=0.0035)
    _add_vibro_emitter_housing(hw_bm, ch_bm, cell_bm, z_base=0.325, z_top=0.640, y_spine=-0.021 * ws, thickness=0.0145, mirror_z=False)
    _add_vibro_emitter_housing(hw_bm, ch_bm, cell_bm, z_base=0.225, z_top=0.520, y_spine=-0.021 * ws, thickness=0.0145, mirror_z=True)

    return [
        _finalize_mesh_object("blades", blade_bm, cache.get(blade_mat), sharp_deg=34.0),
        _finalize_mesh_object("grip", grip_bm, cache.get(grip_mat), sharp_deg=45.0),
        _finalize_mesh_object("shrouds", hw_bm, cache.get(shroud_mat), sharp_deg=38.0),
        _finalize_mesh_object("emitter_chassis", ch_bm, cache.get(chassis_mat), sharp_deg=38.0),
        _finalize_mesh_object("power_cells", cell_bm, cache.get(cell_mat), sharp_deg=45.0),
    ]


def _build_cold_forged_sword(
    cache: WeaponMaterialCache,
    z_pommel: float,
    z_guard: float,
    z_tip: float,
    width_scale: float,
    blade_mat: str,
    guard_mat: str,
    grip_mat: str,
    guard_style: str = "tactical",
    curved_hunter: bool = False,
) -> list[bpy.types.Object]:
    """Cold-forged non-vibrating Short Sword (`w_shortswrd_*`) & Long Sword (`w_lngswrd_*`)."""
    l = z_tip - z_guard
    c = 1.65 if curved_hunter else 1.0
    stations = [
        (z_guard + 0.006,    -0.019 * width_scale, 0.022 * width_scale, 0.0068, 0.0062),
        (z_guard + l * 0.25, -0.019 * width_scale, 0.024 * width_scale * (1.08 if curved_hunter else 1.0), 0.0064, 0.0058),
        (z_guard + l * 0.55, -0.020 * width_scale, 0.024 * width_scale * (1.12 if curved_hunter else 1.0), 0.0058, 0.0052),
        (z_guard + l * 0.80, -0.024 * width_scale * c, 0.019 * width_scale, 0.0046, 0.0040),
        (z_guard + l * 0.93, -0.030 * width_scale * c, 0.004,               0.0028, 0.0024),
        (z_tip,              -0.035 * c,              -0.030 * c,           0.0005, 0.0005),
    ]
    serr = [(z_guard + l * 0.64, 0.016, 0.005), (z_guard + l * 0.72, 0.016, 0.005)] if curved_hunter else None
    blade_bm = build_swept_blade_bm(stations, fuller_depth=0.38, serrations=serr)

    grip_bm, hw_bm = bmesh.new(), bmesh.new()
    _add_grip_assembly(
        grip_bm, hw_bm,
        z_pommel=z_pommel, z_guard=z_guard, r_grip=0.0145,
        guard_y_pos=0.070, guard_y_neg=-0.070, guard_thick=0.019,
        guard_style=guard_style,
    )
    # Sculpted ricasso collar clasp
    _add_chamfered_box(hw_bm, (0.0, 0.0, z_guard + 0.024), (0.016, 0.046 * width_scale, 0.036), bevel=0.0025)
    return [
        _finalize_mesh_object("blade", blade_bm, cache.get(blade_mat), sharp_deg=34.0),
        _finalize_mesh_object("grip", grip_bm, cache.get(grip_mat), sharp_deg=45.0),
        _finalize_mesh_object("guard_pommel", hw_bm, cache.get(guard_mat), sharp_deg=38.0),
    ]


def _build_double_sword(cache: WeaponMaterialCache) -> list[bpy.types.Object]:
    """Cold-forged Double-Bladed Sword (`w_dblswrd_001..004`): Z=[-0.952, +1.304]."""
    up_st = [
        (0.320, -0.018, 0.023, 0.0064, 0.0058),
        (0.680, -0.018, 0.023, 0.0058, 0.0052),
        (1.040, -0.020, 0.019, 0.0046, 0.0042),
        (1.230, -0.022, 0.004, 0.0026, 0.0022),
        (1.304, -0.024, -0.019, 0.0005, 0.0005),
    ]
    lo_st = [
        (0.220, -0.018, 0.023, 0.0064, 0.0058),
        (0.560, -0.018, 0.023, 0.0056, 0.0050),
        (0.840, -0.020, 0.016, 0.0040, 0.0036),
        (0.952, -0.023, -0.018, 0.0005, 0.0005),
    ]
    blade_bm = build_swept_blade_bm(up_st, fuller_depth=0.38, mirror_z=False)
    lo_bm = build_swept_blade_bm(lo_st, fuller_depth=0.38, mirror_z=True)
    _merge_bm(blade_bm, lo_bm); lo_bm.free()

    grip_bm, hw_bm = bmesh.new(), bmesh.new()
    rings = [(-0.215 + (i / 24.0) * 0.530, 0.0138 * (1.05 if i % 2 else 0.96), 0.0155 * (1.05 if i % 2 else 0.96)) for i in range(25)]
    _add_lathed_profile(grip_bm, rings, segs=16, uv_v_scale=7.0)
    for z_g in (0.315, -0.215):
        _add_chamfered_box(hw_bm, (0.0, 0.0, z_g), (0.020, 0.118, 0.018), bevel=0.003)
        _add_chamfered_box(hw_bm, (0.0, 0.0, z_g + (0.024 if z_g > 0 else -0.024)), (0.016, 0.044, 0.032), bevel=0.002)
    return [
        _finalize_mesh_object("blades", blade_bm, cache.get("blade_forged_steel"), sharp_deg=34.0),
        _finalize_mesh_object("grip", grip_bm, cache.get("grip_brown"), sharp_deg=45.0),
        _finalize_mesh_object("guards", hw_bm, cache.get("hilt_steel"), sharp_deg=38.0),
    ]


def _build_plasma_torch(cache: WeaponMaterialCache) -> list[bpy.types.Object]:
    """
    Hero Peragus Mining Plasma Torch (`w_stunbaton_005` / `PlsmaTrch01`):
      - Exact vanilla bounds: X=[-0.028,+0.028], Y=[-0.029,+0.045], Z=[-0.063,+0.331]
      - Nozzle aligned millimeter-exact with live vanilla `sparks`/`sparks01` at Z=0.227..0.243!
    """
    grip_bm, body_bm, ind_bm, cop_bm, core_bm = bmesh.new(), bmesh.new(), bmesh.new(), bmesh.new(), bmesh.new()

    # Insulated rubberized industrial grip (Z=-0.063..+0.078)
    grip_rings = [(-0.060 + (i / 14.0) * 0.136, 0.0175 * (1.06 if i % 2 else 0.94), 0.0205 * (1.06 if i % 2 else 0.94)) for i in range(15)]
    _add_lathed_profile(grip_bm, grip_rings, segs=16, uv_v_scale=6.0)
    # Pommel battery cap & trigger guard collar
    _add_lathed_profile(body_bm, [(-0.063, 0.016, 0.018), (-0.056, 0.021, 0.023), (-0.048, 0.019, 0.021)], segs=12)
    _add_chamfered_box(body_bm, (0.0, 0.004, 0.088), (0.052, 0.056, 0.028), bevel=0.004)
    # Industrial yellow-ochre protective shroud & fuel-cell collar (Z=0.095..0.175)
    _add_chamfered_box(ind_bm, (0.0, 0.002, 0.135), (0.046, 0.048, 0.074), bevel=0.004)
    # Side cooling radiator fin stack on +Y (matching vanilla Y=+0.045 silhouette!)
    for k in range(7):
        zk = 0.115 + k * 0.015
        _add_chamfered_box(cop_bm, (0.0, 0.032, zk), (0.022, 0.024, 0.006), bevel=0.001)
    # Side fuel pipe along -Y
    _add_lathed_profile(cop_bm, [(0.092, 0.006, 0.006), (0.215, 0.006, 0.006)], segs=10, offset=(0.0, -0.022, 0.0))

    # Slotted heavy gunmetal thermal barrel cage (Z=0.170..0.305)
    _add_lathed_profile(body_bm, [(0.170, 0.021, 0.021), (0.205, 0.020, 0.020), (0.215, 0.017, 0.017)], segs=16)
    for i in range(4):
        ang = i * (math.pi * 0.5) + math.pi * 0.25
        rx, ry = 0.0165 * math.cos(ang), 0.0165 * math.sin(ang)
        _add_chamfered_box(body_bm, (rx, ry, 0.252), (0.0065, 0.0065, 0.096), bevel=0.0012, rot_euler=(0.0, 0.0, ang))
    # Scorched copper thermal plasma nozzle tip (Z=0.295..0.331)
    _add_lathed_profile(
        cop_bm,
        [(0.290, 0.020, 0.020), (0.312, 0.016, 0.016), (0.331, 0.010, 0.010)],
        segs=16,
    )
    # Recessed glowing molten plasma core rod visible inside barrel slots (Z=0.210..0.326!)
    _add_lathed_profile(core_bm, [(0.205, 0.010, 0.010), (0.265, 0.0115, 0.0115), (0.326, 0.0065, 0.0065)], segs=12)

    return [
        _finalize_mesh_object("grip", grip_bm, cache.get("grip_rubber"), sharp_deg=45.0),
        _finalize_mesh_object("chassis", body_bm, cache.get("hilt_gunmetal"), sharp_deg=38.0),
        _finalize_mesh_object("mining_shroud", ind_bm, cache.get("hilt_industrial"), sharp_deg=38.0),
        _finalize_mesh_object("copper_nozzle", cop_bm, cache.get("hilt_copper"), sharp_deg=38.0),
        _finalize_mesh_object("plasma_core", core_bm, cache.get("plasma_core"), sharp_deg=45.0),
    ]


def _build_stun_baton(cache: WeaponMaterialCache, heavy: bool = False) -> list[bpy.types.Object]:
    """TSF / Security / Outlaw Stun Batons (`w_stunbaton_001..004`): Z=[-0.063, +0.365]."""
    grip_bm, metal_bm, trim_bm, arc_bm, led_bm = bmesh.new(), bmesh.new(), bmesh.new(), bmesh.new(), bmesh.new()

    grip_rings = [(-0.058 + (i / 14.0) * 0.140, 0.0155 * (1.06 if i % 2 else 0.94), 0.0170 * (1.06 if i % 2 else 0.94)) for i in range(15)]
    _add_lathed_profile(grip_bm, grip_rings, segs=16, uv_v_scale=6.0)
    # Pommel cap & flanged shock-guard collar
    _add_lathed_profile(metal_bm, [(-0.063, 0.015, 0.016), (-0.054, 0.019, 0.020), (-0.046, 0.017, 0.018)], segs=12)
    _add_lathed_profile(metal_bm, [(0.078, 0.019, 0.020), (0.088, 0.027, 0.028), (0.104, 0.022, 0.022)], segs=16)

    # Central conductive fluted shock core (Z=0.104..0.352)
    core_rings = [(0.104, 0.015, 0.015), (0.220, 0.014, 0.014), (0.340, 0.013, 0.013), (0.365, 0.008, 0.008)]
    _add_lathed_profile(metal_bm, core_rings, segs=14, uv_v_scale=5.0)

    # Exposed high-voltage conductive emitter rails + protruding arc-emitter prongs!
    n_prongs = 4 if heavy else 2
    for k in range(n_prongs):
        ang = (k / n_prongs) * math.tau + (0.0 if heavy else math.pi * 0.5)
        cx, cy = 0.0195 * math.cos(ang), 0.0195 * math.sin(ang)
        _add_chamfered_box(trim_bm, (cx, cy, 0.232), (0.0065, 0.0085, 0.242), bevel=0.0014, rot_euler=(0.0, 0.0, ang))
        # Tapered tip arc-prong extending to Z=0.365
        _add_chamfered_box(trim_bm, (cx * 0.85, cy * 0.85, 0.352), (0.0045, 0.0055, 0.028), bevel=0.001, rot_euler=(0.0, 0.0, ang))
    # Insulated capacitor coil rings along barrel
    for zk in (0.145, 0.205, 0.265, 0.322):
        _add_lathed_profile(trim_bm, [(zk - 0.006, 0.018, 0.018), (zk, 0.0215, 0.0215), (zk + 0.006, 0.018, 0.018)], segs=14)

    # Charge status diode on guard collar
    _add_chamfered_box(led_bm, (0.0, 0.024, 0.090), (0.009, 0.005, 0.010), bevel=0.001)
    # Translucent crackling electric-arc field sleeve enveloping emitter rails (Z=0.11..0.356)
    _add_lathed_profile(
        arc_bm,
        [(0.110, 0.021, 0.021), (0.235, 0.023, 0.023), (0.345, 0.021, 0.021), (0.360, 0.012, 0.012)],
        segs=16, uv_v_scale=3.0, cap_bottom=False, cap_top=False,
    )
    return [
        _finalize_mesh_object("grip", grip_bm, cache.get("grip_rubber"), sharp_deg=45.0),
        _finalize_mesh_object("chassis", metal_bm, cache.get("hilt_gunmetal" if heavy else "hilt_steel"), sharp_deg=38.0),
        _finalize_mesh_object("emitter_prongs", trim_bm, cache.get("hilt_bronze" if heavy else "hilt_copper"), sharp_deg=36.0),
        _finalize_mesh_object("charge_led", led_bm, cache.get("cell_amber" if heavy else "cell_cyan"), sharp_deg=45.0),
        _finalize_mesh_object("stun_arc_field", arc_bm, cache.get("stun_arc"), sharp_deg=60.0),
    ]


def _build_quarterstaff(cache: WeaponMaterialCache, electro: bool = False) -> list[bpy.types.Object]:
    """
    TRUE TELESCOPING Quarterstaff (`w_qtrstaff_001..003`):
      - `pr_staff_core`: static central hand-grip sleeve (`Z = -0.072..+0.384`, matches vanilla `off`!)
      - `pr_staff_upper`: telescopes `+0.90 m` along `+Z` when `powered`/`powerup` (`Z -> +1.28 m`)!
      - `pr_staff_lower`: telescopes `-0.88 m` along `-Z` when `powered`/`powerup` (`Z -> -0.95 m`)!
    Driven cleanly by `RedeemedPbrGpu`'s existing `GlbLidSpec` (`pr_lid=True, open_deg=0.0, open_offset=[0,0,dz]`)!
    """
    core_grip_bm, core_hw_bm = bmesh.new(), bmesh.new()
    # Central hand-held sleeve (Z=-0.072..+0.384)
    g_rings = [(-0.045 + (i / 18.0) * 0.400, 0.0150 * (1.04 if i % 2 else 0.96), 0.0150 * (1.04 if i % 2 else 0.96)) for i in range(19)]
    _add_lathed_profile(core_grip_bm, g_rings, segs=16, uv_v_scale=7.0)
    # Machined locking collars at both ends of core sleeve
    _add_lathed_profile(core_hw_bm, [(-0.072, 0.0155, 0.0155), (-0.060, 0.0185, 0.0185), (-0.044, 0.0165, 0.0165)], segs=16)
    _add_lathed_profile(core_hw_bm, [(0.354, 0.0165, 0.0165), (0.370, 0.0185, 0.0185), (0.384, 0.0155, 0.0155)], segs=16)

    # Upper telescoping shaft: nested inside core in rest pose (Z=-0.52..+0.376), slides +0.90 -> Z=+0.38..+1.276!
    # Wait: to stay cleanly inside `off` bounding box when closed, author a sleek compact nested
    # section (`Z = -0.060..+0.376`) and telescope via `open_offset = [0, 0, +0.90]`? Wait — if the
    # segment is only 0.43 m long and shifts +0.90 m, there would be a gap!
    # Solution: 2 nested upper stages (`upper_mid` offset +0.44, `upper_tip` offset +0.88) AND
    # 2 nested lower stages (`lower_mid` offset -0.43, `lower_tip` offset -0.86) — JUST LIKE VANILLA
    # `w_qtrstaff_001` (which literally has 3 telescoping tubes per end)!! ZERO gap when open, ZERO poke when closed!!
    shaft_mat = cache.get("blade_forcepike_vibro" if electro else "blade_forged_steel")
    tip_mat = cache.get("hilt_bronze" if electro else "hilt_gunmetal")

    objs = [
        _finalize_mesh_object("pr_staff_core_grip", core_grip_bm, cache.get("grip_dark" if electro else "grip_brown"), sharp_deg=45.0),
        _finalize_mesh_object("pr_staff_core_collars", core_hw_bm, tip_mat, sharp_deg=38.0),
    ]

    def _make_tele_stage(name: str, z0: float, z1: float, r: float, open_dz: float, is_tip: bool, tip_sign: float) -> bpy.types.Object:
        bm = bmesh.new()
        rings = [(z0, r, r), (z1, r, r)]
        if is_tip:
            if tip_sign > 0:
                rings = [(z0, r, r), (z1 - 0.055, r, r), (z1 - 0.040, r * 1.32, r * 1.32), (z1 - 0.015, r * 1.24, r * 1.24), (z1, r * 0.65, r * 0.65)]
            else:
                rings = [(z0, r * 0.65, r * 0.65), (z0 + 0.015, r * 1.24, r * 1.24), (z0 + 0.040, r * 1.32, r * 1.32), (z0 + 0.055, r, r), (z1, r, r)]
        _add_lathed_profile(bm, rings, segs=16, uv_v_scale=5.0)
        obj = _finalize_mesh_object(name, bm, shaft_mat, sharp_deg=36.0)
        obj["pr_lid"] = True
        obj["open_deg"] = 0.0
        obj["open_offset"] = [0.0, 0.0, open_dz]
        return obj

    # Closed: all tubes nest cleanly inside Z=[-0.072, +0.382] (0.45 m baton!)
    # Open (powered): 4+ cm sleeve overlap at every joint -> ZERO gaps across Z=[-0.892, +1.202]!
    objs.append(_make_tele_stage("pr_lid_up1", -0.070, 0.378, 0.0132, +0.410, False, +1.0))
    objs.append(_make_tele_stage("pr_lid_up2", -0.070, 0.382, 0.0112, +0.820, True,  +1.0))
    objs.append(_make_tele_stage("pr_lid_lo1", -0.070, 0.375, 0.0132, -0.410, False, -1.0))
    objs.append(_make_tele_stage("pr_lid_lo2", -0.072, 0.375, 0.0112, -0.820, True,  -1.0))

    if electro:
        # Subtle glowing electro-striker rings riding with the tips!
        for name, zc, dz in [("pr_lid_ecap_up", 0.344, +0.820), ("pr_lid_ecap_lo", -0.034, -0.820)]:
            ebm = bmesh.new()
            _add_lathed_profile(ebm, [(zc - 0.008, 0.0156, 0.0156), (zc + 0.008, 0.0156, 0.0156)], segs=16)
            eo = _finalize_mesh_object(name, ebm, cache.get("cell_cyan"), sharp_deg=45.0)
            eo["pr_lid"] = True
            eo["open_deg"] = 0.0
            eo["open_offset"] = [0.0, 0.0, dz]
            objs.append(eo)

    return objs


def _build_force_pike(cache: WeaponMaterialCache) -> list[bpy.types.Object]:
    """
    Force Pike / Gand Shockstaff (`w_forcepike_001`):
      - Exact vanilla bounds: Z=[-0.787, +1.330], grip@(0,0,0), SparkImmeter@Z=1.177!
    """
    shaft_bm, grip_bm, head_bm, blade_bm, arc_bm, led_bm = (
        bmesh.new(), bmesh.new(), bmesh.new(), bmesh.new(), bmesh.new(), bmesh.new()
    )

    # Full fluted alloy shaft (Z=-0.73..+0.96) + weighted counter-pommel spike (-0.787)
    _add_lathed_profile(
        shaft_bm,
        [
            (-0.787, 0.002, 0.002),
            (-0.740, 0.024, 0.024),
            (-0.700, 0.017, 0.017),
            (-0.260, 0.0145, 0.0145),
            (0.360,  0.0145, 0.0145),
            (0.880,  0.0155, 0.0155),
            (0.960,  0.0210, 0.0210),
        ],
        segs=16, uv_v_scale=4.0,
    )
    # Ribbed dual-hand combat grip centered on grip origin (Z=-0.24..+0.34)
    g_rings = [(-0.240 + (i / 24.0) * 0.580, 0.0168 * (1.05 if i % 2 else 0.96), 0.0168 * (1.05 if i % 2 else 0.96)) for i in range(25)]
    _add_lathed_profile(grip_bm, g_rings, segs=16, uv_v_scale=7.0)

    # Sculpted electro-vibro emitter collar & flanged shroud (Z=0.94..1.10)
    _add_lathed_profile(
        head_bm,
        [
            (0.935, 0.019, 0.019),
            (0.965, 0.029, 0.029),
            (1.035, 0.025, 0.025),
            (1.085, 0.019, 0.019),
        ],
        segs=16,
    )
    # 4 aerodynamic emitter fins + stun-emitter prongs framing the tip up to Z=1.19
    for k in range(4):
        ang = k * math.pi * 0.5
        cx, cy = 0.023 * math.cos(ang), 0.023 * math.sin(ang)
        _add_chamfered_box(head_bm, (cx, cy, 1.075), (0.006, 0.012, 0.165), bevel=0.0014, rot_euler=(0.0, 0.0, ang))
    # Glowing electro-capacitance ring at Z=1.170 (millimeter-aligned with vanilla SparkImmeter@1.177!)
    _add_lathed_profile(led_bm, [(1.145, 0.015, 0.015), (1.178, 0.0165, 0.0165), (1.192, 0.013, 0.013)], segs=16)

    # Razor-sharp double-edged vibro-spearhead tip (Z=1.04..1.330, bold silhouette at gameplay distance!)
    pike_st = [
        (1.040, -0.017, 0.017, 0.0078, 0.0074),
        (1.135, -0.028, 0.028, 0.0072, 0.0068),
        (1.225, -0.018, 0.018, 0.0050, 0.0046),
        (1.285, -0.009, 0.009, 0.0028, 0.0024),
        (1.330,  0.000, 0.000, 0.0005, 0.0005),
    ]
    blade_bm = build_swept_blade_bm(pike_st, fuller_depth=0.35)
    # Subtle translucent electric-arc energy coil hugging the upper & lower shaft (honoring vanilla `electro`!)
    _add_lathed_profile(arc_bm, [(0.42, 0.0185, 0.0185), (0.94, 0.0195, 0.0195), (1.19, 0.022, 0.022)], segs=16, cap_bottom=False, cap_top=False)

    return [
        _finalize_mesh_object("shaft", shaft_bm, cache.get("hilt_gunmetal"), sharp_deg=38.0),
        _finalize_mesh_object("grip", grip_bm, cache.get("grip_dark"), sharp_deg=45.0),
        _finalize_mesh_object("emitter_head", head_bm, cache.get("hilt_steel"), sharp_deg=36.0),
        _finalize_mesh_object("spear_blade", blade_bm, cache.get("blade_forcepike_vibro"), sharp_deg=32.0),
        _finalize_mesh_object("spark_collar", led_bm, cache.get("cell_cyan"), sharp_deg=45.0),
        _finalize_mesh_object("electro_field", arc_bm, cache.get("stun_arc"), sharp_deg=60.0),
    ]


def _build_gamorrean_waraxe(cache: WeaponMaterialCache, vibro_arggarok: bool = False) -> list[bpy.types.Object]:
    """
    Gamorrean Battleaxe / Cleaver (`w_waraxe_001, 003`) & Legendary Arg'garok (`w_waraxe_002`):
      - Exact vanilla bounds: X=[-0.038,+0.039], Y=[-0.149,+0.203], Z=[-0.217,+0.812]
      - Primary razor crescent blade extends to +Y=+0.203; rear armor-piercing spike to -Y=-0.149!
    """
    haft_bm, grip_bm, iron_bm = bmesh.new(), bmesh.new(), bmesh.new()

    # Heavy octagonal/oval ironwood haft (Z=-0.19..+0.74)
    _add_lathed_profile(
        haft_bm,
        [(-0.185, 0.016, 0.019), (0.180, 0.017, 0.021), (0.440, 0.018, 0.022), (0.740, 0.018, 0.022)],
        segs=12, uv_v_scale=4.0,
    )
    # Braided dark leather grip sleeve (Z=-0.15..+0.18) + upper collar wrap (0.34..0.48)
    g_rings = [(-0.145 + (i / 14.0) * 0.310, 0.0178 * (1.05 if i % 2 else 0.96), 0.0215 * (1.05 if i % 2 else 0.96)) for i in range(15)]
    _add_lathed_profile(grip_bm, g_rings, segs=14, uv_v_scale=6.0)
    c_rings = [(0.340 + (i / 8.0) * 0.140, 0.022 * (1.06 if i % 2 else 0.95), 0.025 * (1.06 if i % 2 else 0.95)) for i in range(9)]
    _add_lathed_profile(grip_bm, c_rings, segs=14, uv_v_scale=6.0)

    # Spiked heavy iron pommel (-0.217) + riveted iron socket head + top spear finial (+0.812)
    _add_lathed_profile(iron_bm, [(-0.217, 0.003, 0.003), (-0.195, 0.023, 0.026), (-0.175, 0.020, 0.023)], segs=10)
    _add_chamfered_box(iron_bm, (0.0, 0.0, 0.610), (0.044, 0.056, 0.215), bevel=0.005)
    # Top spear finial spike (+0.72..+0.812)
    _add_lathed_profile(iron_bm, [(0.715, 0.020, 0.024), (0.745, 0.016, 0.018), (0.812, 0.001, 0.001)], segs=8)
    # Wicked forged tapered diamond armor-piercing rear war-pick fluke extending to -Y=-0.149!
    pick_bm = bmesh.new()
    _add_lathed_profile(
        pick_bm,
        [
            (0.000, 0.013, 0.017),
            (0.045, 0.010, 0.013),
            (0.095, 0.006, 0.008),
            (0.132, 0.001, 0.001),
        ],
        segs=4,
        uv_v_scale=6.0,
    )
    bmesh.ops.transform(
        pick_bm,
        matrix=Matrix.Translation(Vector((0.0, -0.018, 0.668))) @ Euler((math.pi * 0.52, 0.0, 0.0), "XYZ").to_matrix().to_4x4(),
        verts=pick_bm.verts,
    )
    _merge_bm(iron_bm, pick_bm)
    pick_bm.free()

    # Lower tapered rear breaker spike (-Y=-0.105)
    pick2_bm = bmesh.new()
    _add_lathed_profile(
        pick2_bm,
        [
            (0.000, 0.010, 0.013),
            (0.048, 0.006, 0.008),
            (0.088, 0.001, 0.001),
        ],
        segs=4,
        uv_v_scale=6.0,
    )
    bmesh.ops.transform(
        pick2_bm,
        matrix=Matrix.Translation(Vector((0.0, -0.018, 0.545))) @ Euler((math.pi * 0.60, 0.0, 0.0), "XYZ").to_matrix().to_4x4(),
        verts=pick2_bm.verts,
    )
    _merge_bm(iron_bm, pick2_bm)
    pick2_bm.free()

    # Sweeping hollow-ground razor crescent axe blade extending to +Y=+0.203!
    blade_bm = build_crescent_axe_blade_bm(
        z_bot=0.395, z_top=0.790, y_socket=0.020, y_belly=0.203,
        t_socket=0.0155, t_ridge=0.0105, n_arc=16,
    )

    objs = [
        _finalize_mesh_object("haft", haft_bm, cache.get("wood_haft"), sharp_deg=45.0),
        _finalize_mesh_object("grip_wrap", grip_bm, cache.get("grip_dark"), sharp_deg=45.0),
        _finalize_mesh_object("iron_head_socket", iron_bm, cache.get("hilt_gunmetal"), sharp_deg=36.0),
        _finalize_mesh_object("axe_blade", blade_bm, cache.get("blade_axe_vibro" if vibro_arggarok else "blade_forged_dark"), sharp_deg=34.0),
    ]
    if vibro_arggarok:
        # Bolted bronze ultrasonic resonator clamp + smoldering amber-crimson vibro core!
        res_bm, cell_bm = bmesh.new(), bmesh.new()
        _add_chamfered_box(res_bm, (0.0, 0.028, 0.610), (0.056, 0.048, 0.135), bevel=0.004)
        for sx in (-1.0, 1.0):
            _add_chamfered_box(cell_bm, (sx * 0.029, 0.032, 0.610), (0.003, 0.012, 0.068), bevel=0.0008)
        objs.append(_finalize_mesh_object("vibro_resonator", res_bm, cache.get("hilt_sith_bronze"), sharp_deg=36.0))
        objs.append(_finalize_mesh_object("vibro_cell", cell_bm, cache.get("cell_crimson"), sharp_deg=45.0))
    return objs


def _build_wookiee_warblade(cache: WeaponMaterialCache) -> list[bpy.types.Object]:
    """Freyyr's Warblade / Wookiee Twin Ryyk Warblade (`w_warblade_001`): Z=[-1.131, +1.125]."""
    up_st = [
        (0.255, -0.024, 0.034, 0.0076, 0.0072),
        (0.540, -0.028, 0.040, 0.0074, 0.0070),
        (0.840, -0.034, 0.038, 0.0066, 0.0060),
        (1.030, -0.044, 0.018, 0.0046, 0.0040),
        (1.125, -0.054, -0.042, 0.0006, 0.0006),
    ]
    lo_st = [
        (0.255, -0.024, 0.034, 0.0076, 0.0072),
        (0.540, -0.028, 0.040, 0.0074, 0.0070),
        (0.840, -0.034, 0.038, 0.0066, 0.0060),
        (1.035, -0.044, 0.018, 0.0046, 0.0040),
        (1.131, -0.054, -0.042, 0.0006, 0.0006),
    ]
    blade_bm = build_swept_blade_bm(up_st, fuller_depth=0.42, mirror_z=False)
    lo_bm = build_swept_blade_bm(lo_st, fuller_depth=0.42, mirror_z=True)
    _merge_bm(blade_bm, lo_bm); lo_bm.free()

    wood_bm, bronze_bm, grip_bm = bmesh.new(), bmesh.new(), bmesh.new()
    # Central Kashyyyk carved wroshyr-wood core & wrapped leather twin-hand grip
    _add_lathed_profile(wood_bm, [(-0.255, 0.016, 0.021), (0.255, 0.016, 0.021)], segs=14, uv_v_scale=5.0)
    g_rings = [(-0.205 + (i / 20.0) * 0.410, 0.0172 * (1.05 if i % 2 else 0.96), 0.0222 * (1.05 if i % 2 else 0.96)) for i in range(21)]
    _add_lathed_profile(grip_bm, g_rings, segs=16, uv_v_scale=7.0)
    # Twin forged antique-bronze Kashyyyk animalistic guards & blade clasps
    for z_g in (0.250, -0.250):
        _add_chamfered_box(bronze_bm, (0.0, 0.0, z_g), (0.024, 0.165, 0.024), bevel=0.004)
        _add_chamfered_box(bronze_bm, (0.0, 0.0, z_g + (0.036 if z_g > 0 else -0.036)), (0.020, 0.068, 0.056), bevel=0.003)
    return [
        _finalize_mesh_object("warblades", blade_bm, cache.get("blade_forged_dark"), sharp_deg=34.0),
        _finalize_mesh_object("wroshyr_core", wood_bm, cache.get("wood_haft"), sharp_deg=45.0),
        _finalize_mesh_object("leather_wrap", grip_bm, cache.get("grip_brown"), sharp_deg=45.0),
        _finalize_mesh_object("bronze_guards", bronze_bm, cache.get("hilt_bronze"), sharp_deg=36.0),
    ]


def _build_gaffi_stick(cache: WeaponMaterialCache) -> list[bpy.types.Object]:
    """Tusken Raider Gaderffii / Gaffi Stick (`w_gaffi_001`): Z=[-0.205, +0.820], Y=[-0.040, +0.147]."""
    shaft_bm, wrap_bm, iron_bm = bmesh.new(), bmesh.new(), bmesh.new()

    # Hand-forged slightly irregular hammered dark-iron shaft (Z=-0.12..+0.64)
    _add_lathed_profile(
        shaft_bm,
        [(-0.125, 0.015, 0.015), (0.000, 0.0145, 0.0145), (0.350, 0.0145, 0.0145), (0.640, 0.0155, 0.0155)],
        segs=12, uv_v_scale=4.0,
    )
    # Desert rawhide grip wrapping along mid-shaft
    w_rings = [(-0.080 + (i / 18.0) * 0.560, 0.0168 * (1.05 if i % 2 else 0.95), 0.0168 * (1.05 if i % 2 else 0.95)) for i in range(19)]
    _add_lathed_profile(wrap_bm, w_rings, segs=12, uv_v_scale=6.0)

    # Curved brutal club-axe elbow at base (Z=-0.205, hooking toward +Y=+0.147!)
    _add_chamfered_box(iron_bm, (0.0, 0.045, -0.145), (0.032, 0.115, 0.038), bevel=0.006, rot_euler=(-0.38, 0.0, 0.0))
    _add_chamfered_box(iron_bm, (0.0, 0.108, -0.175), (0.038, 0.072, 0.056), bevel=0.008, rot_euler=(-0.55, 0.0, 0.0))
    # Rear spike counterweight on elbow (-Y)
    _add_chamfered_box(iron_bm, (0.0, -0.024, -0.135), (0.016, 0.036, 0.020), bevel=0.003)

    # Quad-flanged forged iron mace head (Z=0.63..0.74) + lethal needle spearhead spike (+0.820)
    _add_lathed_profile(iron_bm, [(0.625, 0.017, 0.017), (0.680, 0.022, 0.022), (0.745, 0.014, 0.014), (0.820, 0.001, 0.001)], segs=10)
    for k in range(4):
        ang = k * math.pi * 0.5
        cx, cy = 0.028 * math.cos(ang), 0.028 * math.sin(ang)
        _add_chamfered_box(iron_bm, (cx, cy, 0.682), (0.007, 0.038, 0.095), bevel=0.002, rot_euler=(0.0, 0.0, ang))

    return [
        _finalize_mesh_object("shaft", shaft_bm, cache.get("hilt_gunmetal"), sharp_deg=38.0),
        _finalize_mesh_object("rawhide_wrap", wrap_bm, cache.get("grip_brown"), sharp_deg=45.0),
        _finalize_mesh_object("gaffi_heads", iron_bm, cache.get("blade_forged_dark"), sharp_deg=34.0),
    ]


# ---------------------------------------------------------------------------
# 4. Complete 22-Hero Sculpt Registry & 41-Model Manifest Mapping
# ---------------------------------------------------------------------------

BUILDERS: list[tuple[str, Callable[[WeaponMaterialCache], list[bpy.types.Object]]]] = [
    # --- Vibroblades (4 bespoke variants) ---
    ("pr_wpn_vibroblade", lambda c: _build_single_vibroblade(
        c, "blade_durasteel_vibro", "hilt_bronze", "hilt_gunmetal", "grip_dark", "cell_cyan", "tactical")),
    ("pr_wpn_vibrocutter", lambda c: _build_single_vibroblade(
        c, "blade_cutter_vibro", "hilt_industrial", "hilt_copper", "grip_rubber", "cell_amber", "industrial",
        industrial=True, serrated=True, wider_cutter=True)),
    ("pr_wpn_vibroblade_zabrak", lambda c: _build_single_vibroblade(
        c, "blade_sith_vibro", "hilt_sith_bronze", "hilt_gunmetal", "grip_crimson", "cell_crimson", "sith",
        serrated=True, pommel_spike=True)),
    ("pr_wpn_vibroblade_elite", lambda c: _build_single_vibroblade(
        c, "blade_echani_vibro", "hilt_echani_silver", "hilt_gunmetal", "grip_echani", "cell_cyan", "echani")),

    # --- Vibroswords (5 bespoke variants) ---
    ("pr_wpn_vibrosword", lambda c: _build_single_vibrosword(
        c, "blade_durasteel_vibro", "hilt_bronze", "hilt_gunmetal", "grip_dark", "cell_cyan", "tactical")),
    ("pr_wpn_vibrosword_echani", lambda c: _build_single_vibrosword(
        c, "blade_echani_vibro", "hilt_echani_silver", "hilt_steel", "grip_echani", "cell_cyan", "echani")),
    ("pr_wpn_vibrosword_sith", lambda c: _build_single_vibrosword(
        c, "blade_sith_vibro", "hilt_sith_bronze", "hilt_gunmetal", "grip_crimson", "cell_crimson", "sith",
        serrated=True, pommel_spike=True)),
    ("pr_wpn_vibrosword_mando", lambda c: _build_single_vibrosword(
        c, "blade_mando_vibro", "hilt_gunmetal", "hilt_bronze", "grip_brown", "cell_amber", "industrial",
        serrated=True)),
    ("pr_wpn_vibrosword_ancient", lambda c: _build_single_vibrosword(
        c, "blade_ancient_vibro", "hilt_bronze", "hilt_gunmetal", "grip_dark", "cell_violet", "echani",
        ancient_offset=True)),

    # --- Vibro Double-Blades (4 bespoke variants) ---
    ("pr_wpn_vibro_double", lambda c: _build_vibro_double_blade(
        c, "blade_durasteel_vibro", "hilt_bronze", "hilt_gunmetal", "grip_dark", "cell_cyan")),
    ("pr_wpn_vibro_double_sith", lambda c: _build_vibro_double_blade(
        c, "blade_sith_vibro", "hilt_sith_bronze", "hilt_gunmetal", "grip_crimson", "cell_crimson", serrated=True)),
    ("pr_wpn_vibro_double_zhaboka", lambda c: _build_vibro_double_blade(
        c, "blade_mando_vibro", "hilt_sith_bronze", "hilt_gunmetal", "grip_brown", "cell_amber", narrow_spear=True)),
    ("pr_wpn_vibro_double_trand", lambda c: _build_vibro_double_blade(
        c, "blade_cutter_vibro", "hilt_gunmetal", "hilt_copper", "grip_brown", "cell_amber", broad_cleaver=True, serrated=True)),

    # --- Cold-Forged Short / Long / Double Swords (5 bespoke variants) ---
    ("pr_wpn_shortsword", lambda c: _build_cold_forged_sword(
        c, -0.140, 0.068, 0.890, 1.0, "blade_forged_steel", "hilt_steel", "grip_brown", "tactical", False)),
    ("pr_wpn_shortsword_ryyk", lambda c: _build_cold_forged_sword(
        c, -0.140, 0.068, 0.890, 1.18, "blade_forged_dark", "hilt_bronze", "grip_dark", "sith", True)),
    ("pr_wpn_longsword", lambda c: _build_cold_forged_sword(
        c, -0.211, 0.072, 1.044, 1.06, "blade_forged_steel", "hilt_steel", "grip_brown", "tactical", False)),
    ("pr_wpn_longsword_ornate", lambda c: _build_cold_forged_sword(
        c, -0.211, 0.072, 1.044, 1.18, "blade_forged_dark", "hilt_bronze", "grip_dark", "echani", True)),
    ("pr_wpn_double_sword", _build_double_sword),

    # --- Peragus Plasma Torch & Stun Batons (3 bespoke variants) ---
    ("pr_wpn_plasma_torch", _build_plasma_torch),
    ("pr_wpn_stunbaton", lambda c: _build_stun_baton(c, heavy=False)),
    ("pr_wpn_stunbaton_heavy", lambda c: _build_stun_baton(c, heavy=True)),

    # --- Telescoping Quarterstaffs (2 bespoke variants) ---
    ("pr_wpn_qtrstaff_electro", lambda c: _build_quarterstaff(c, electro=True)),
    ("pr_wpn_qtrstaff", lambda c: _build_quarterstaff(c, electro=False)),

    # --- Polearms, Battleaxes, Wookiee Warblade & Gaffi Stick (5 bespoke variants) ---
    ("pr_wpn_forcepike", _build_force_pike),
    ("pr_wpn_waraxe", lambda c: _build_gamorrean_waraxe(c, vibro_arggarok=False)),
    ("pr_wpn_waraxe_arggarok", lambda c: _build_gamorrean_waraxe(c, vibro_arggarok=True)),
    ("pr_wpn_warblade", _build_wookiee_warblade),
    ("pr_wpn_gaffi", _build_gaffi_stick),
]

# Complete 1:1 mapping of ALL 41 retail KOTOR II melee weapon MDLs (ZERO lightsabers or blasters!)
WEAPON_MANIFEST_ENTRIES: list[tuple[str, str, str]] = [
    # Vibroblades (baseitem 5)
    ("w_vbroshort_001", "models/pr_wpn_vibroblade.glb", "Vibroblade"),
    ("w_vbroshort_002", "models/pr_wpn_vibrocutter.glb", "Vibrocutter / Tehk'la Blade"),
    ("w_vbroshort_003", "models/pr_wpn_vibroblade_zabrak.glb", "Zabrak Vibroblade"),
    ("w_vbroshort_004", "models/pr_wpn_vibroblade_elite.glb", "Masterwork Cortosis Vibroblade"),
    # Vibroswords (baseitem 3)
    ("w_vbroswrd_001", "models/pr_wpn_vibrosword.glb", "Vibrosword"),
    ("w_vbroswrd_002", "models/pr_wpn_vibrosword_echani.glb", "Echani Vibrosword"),
    ("w_vbroswrd_003", "models/pr_wpn_vibrosword_sith.glb", "Sith Tremor Sword"),
    ("w_vbroswrd_004", "models/pr_wpn_vibrosword_mando.glb", "Mandalorian Vibrosword"),
    ("w_vbroswrd_005", "models/pr_wpn_vibrosword_mando.glb", "Heavy Beskar-Alloy Vibrosword"),
    ("w_vbroswrd_006", "models/pr_wpn_vibrosword_ancient.glb", "Ancient Ceremonial Vibrosword"),
    # Vibro Double-Blades (baseitem 7)
    ("w_vbrdblswd_001", "models/pr_wpn_vibro_double.glb", "Vibro Double-Blade"),
    ("w_vbrdblswd_002", "models/pr_wpn_vibro_double_sith.glb", "Sith War Sword"),
    ("w_vbrdblswd_003", "models/pr_wpn_vibro_double_zhaboka.glb", "Zhaboka"),
    ("w_vbrdblswd_004", "models/pr_wpn_vibro_double_trand.glb", "Trandoshan Double-Blade"),
    # Short Swords (baseitem 4)
    ("w_shortswrd_001", "models/pr_wpn_shortsword.glb", "Short Sword"),
    ("w_shortswrd_002", "models/pr_wpn_shortsword.glb", "Rodian Blade"),
    ("w_shortswrd_003", "models/pr_wpn_shortsword_ryyk.glb", "Ryyk Blade"),
    ("w_shortswrd_004", "models/pr_wpn_shortsword_ryyk.glb", "Rodian Death Blade"),
    # Long Swords (baseitem 2)
    ("w_lngswrd_001", "models/pr_wpn_longsword.glb", "Long Sword"),
    ("w_lngswrd_002", "models/pr_wpn_longsword.glb", "Mercenary Long Sword"),
    ("w_lngswrd_003", "models/pr_wpn_longsword_ornate.glb", "Shyarn"),
    ("w_lngswrd_004", "models/pr_wpn_longsword.glb", "Tempered Long Sword"),
    ("w_lngswrd_005", "models/pr_wpn_longsword_ornate.glb", "Trandoshan Sword"),
    # Double-Bladed Swords (baseitem 6)
    ("w_dblswrd_001", "models/pr_wpn_double_sword.glb", "Double-Bladed Sword"),
    ("w_dblswrd_002", "models/pr_wpn_double_sword.glb", "Double-Bladed Sword Var 2"),
    ("w_dblswrd_003", "models/pr_wpn_double_sword.glb", "Double-Bladed Sword Var 3"),
    ("w_dblswrd_004", "models/pr_wpn_double_sword.glb", "Double-Bladed Sword Var 4"),
    # Stun Batons & Peragus Plasma Torch (baseitem 1)
    ("w_stunbaton_001", "models/pr_wpn_stunbaton.glb", "Energy / Stun Baton"),
    ("w_stunbaton_002", "models/pr_wpn_stunbaton.glb", "TSF Security Baton"),
    ("w_stunbaton_003", "models/pr_wpn_stunbaton_heavy.glb", "Exchange Negotiator"),
    ("w_stunbaton_004", "models/pr_wpn_stunbaton_heavy.glb", "Gand Silencer / Discharger"),
    ("w_stunbaton_005", "models/pr_wpn_plasma_torch.glb", "Peragus Mining Plasma Torch"),
    # Telescoping Quarterstaffs (baseitem 0)
    ("w_qtrstaff_001", "models/pr_wpn_qtrstaff_electro.glb", "Geonosian Electro-Staff"),
    ("w_qtrstaff_002", "models/pr_wpn_qtrstaff.glb", "Echani Battle Staff"),
    ("w_qtrstaff_003", "models/pr_wpn_qtrstaff.glb", "Quarterstaff"),
    # Force Pike, Gamorrean Battleaxes, Wookiee Warblade, Gaffi Stick (baseitems 93, 80, 79, 78)
    ("w_forcepike_001", "models/pr_wpn_forcepike.glb", "Force Pike / Gand Shockstaff"),
    ("w_waraxe_001", "models/pr_wpn_waraxe.glb", "Gamorrean War Axe"),
    ("w_waraxe_002", "models/pr_wpn_waraxe_arggarok.glb", "Arg'garok"),
    ("w_waraxe_003", "models/pr_wpn_waraxe.glb", "Gamorrean Cleaver"),
    ("w_warblade_001", "models/pr_wpn_warblade.glb", "Freyyr's / Wookiee Warblade"),
    ("w_gaffi_001", "models/pr_wpn_gaffi.glb", "Gaffi Stick"),
]


def write_weapon_manifest(pack_dir: Path) -> Path:
    manifest_path = pack_dir / "weapon_models.toml"
    lines = [
        "# Project Redemption — Clean-Room 3951 BBY Melee Weapons PBR Overhaul Manifest",
        "#",
        "# Loaded automatically by `tsl_render::weapon_overhaul::load_weapon_redeemed_models()`.",
        "# Strictly scoped to KOTOR II melee weapons (`ObjectKind::Item` + standalone `--model` preview);",
        "# NEVER touches lightsabers (`w_lghtsbr*`, `w_dblsbr*`, `w_shortsbr*`) or blasters.",
        "",
        "version = 1",
        "",
        "[models]",
    ]
    for key, rel, desc in WEAPON_MANIFEST_ENTRIES:
        lines.append(f'{key} = "{rel}"  # {desc}')
    lines.append("")
    manifest_path.parent.mkdir(parents=True, exist_ok=True)
    manifest_path.write_text("\n".join(lines), encoding="utf-8")
    return manifest_path


def main() -> int:
    argv = sys.argv[sys.argv.index("--") + 1 :] if "--" in sys.argv else []
    parser = argparse.ArgumentParser(description="Build Project Redemption 3951 BBY Melee Weapons PBR GLB Suite")
    parser.add_argument("--pack-dir", type=Path, default=REPO_ROOT / "pack", help="Output pack directory")
    parser.add_argument("--only", type=str, default="", help="Comma-separated stems to build")
    parser.add_argument("--no-manifest", action="store_true", help="Skip rewriting pack/weapon_models.toml")
    args = parser.parse_args(argv)

    pack_dir: Path = args.pack_dir.resolve()
    models_dir = pack_dir / "models"
    models_dir.mkdir(parents=True, exist_ok=True)
    only = {s.strip() for s in args.only.split(",") if s.strip()} or None

    print(f"[melee-weapons] Generating {len(BUILDERS)} clean-room 3951 BBY PBR melee weapons -> {models_dir}")
    with tempfile.TemporaryDirectory(prefix="pr_wpn_tex_") as tmp_str:
        cache = WeaponMaterialCache(Path(tmp_str))
        for stem, builder in BUILDERS:
            if only and stem not in only:
                continue
            clear_scene()
            cache.reset_for_scene()
            objs = [o for o in builder(cache) if o is not None]
            out_glb = models_dir / f"{stem}.glb"
            # CRITICAL: target_min_z=None preserves exact (0, 0, 0) hand-grip origin!
            bmin, bmax = export_odyssey_glb(objs, out_glb, target_min_z=None)
            sx, sy, sz = bmax[0] - bmin[0], bmax[1] - bmin[1], bmax[2] - bmin[2]
            tris = sum(len(o.data.polygons) for o in objs if o.type == "MESH" and o.data is not None)
            kb = out_glb.stat().st_size / 1024.0
            print(
                f"  wrote {out_glb.name:32s} ({kb:6.1f} KB, {tris:5d} tris) | "
                f"X=[{bmin[0]:+.3f},{bmax[0]:+.3f}] Y=[{bmin[1]:+.3f},{bmax[1]:+.3f}] Z=[{bmin[2]:+.3f},{bmax[2]:+.3f}]"
            )

    if not args.no_manifest:
        manifest = write_weapon_manifest(pack_dir)
        print(f"[melee-weapons] Wrote manifest: {manifest} ({len(WEAPON_MANIFEST_ENTRIES)} melee weapons mapped)")
    return 0


if __name__ == "__main__":
    try:
        sys.exit(main())
    except Exception as exc:
        import traceback
        traceback.print_exc()
        sys.exit(1)
