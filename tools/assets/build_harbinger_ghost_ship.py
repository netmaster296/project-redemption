#!/usr/bin/env python3
"""
Project Redemption -- Wave 7C Track 13 (Entry #147):
153har Engine Bays & Ship-Wide Harbinger "Ghost Ship" Overhaul
(151har, 152har [excluding VIP suites 152har17/23/24/25], 153har; 154har STRICTLY EXCLUDED!)

Clean-Room 3951 BBY Republic Hammerhead-Class Warship PBR Builder,
Actual-Retail-.mdl 13-Axis SAT Zero-Clipping Validator & Pure-ASCII TOML Emitter.

8 Bespoke Hero GLBs (Blender 4.5 CPU-only -t 4, native Odyssey +Z-up, front = -Y,
100% POT <= 512px procedural PBR BC+MR+NM+AO, emissiveFactor <= 0.70, emissiveStrength <= 1.0,
0.0% inverted UVs, 0 degenerate tris, 0 red backfaces, pure Canon Aurebesh ONLY):

  153har Engine Bays & Turbine Deck:
    1. pack/models/pr_har153_ion_turbine.glb       -- Weathered Republic ion-turbine & reactor conduits
    2. pack/models/pr_har153_coolant_manifold.glb  -- Coolant manifold risers, handwheels & BLEND vapor
    3. pack/models/pr_har153_relay_cabinet.glb     -- Severed-relay junction cabinet & frayed cabling
    4. pack/models/pr_har153_catwalk_stanchion.glb -- Bolted catwalk standby lamp bollard & deck conduit

  Ship-Wide Harbinger "Ghost Ship" Abandoned Storytelling (151har, 152har non-VIP, 153har):
    5. pack/models/pr_har_ghost_duty_station.glb   -- Abandoned officer console, tipped chair, coffee mug, datapad
    6. pack/models/pr_har_ghost_trooper_kit.glb    -- Left-behind Republic trooper helmet & propped field pack
    7. pack/models/pr_har_ghost_emerg_panel.glb    -- Slim dying auxiliary emergency strip & exposed conduit box
    8. pack/models/pr_har_ghost_coolant_haze.glb   -- Flush walkable deck vent grate & low BLEND coolant haze

Usage:
  # 1. Build all 8 GLBs via Blender 4.5 CPU-only:
  & "C:\\Program Files\\Blender Foundation\\Blender 4.5\\blender.exe" --background -t 4 --python-exit-code 1 `
      --python tools/assets/build_harbinger_ghost_ship.py -- --pack-dir pack

  # 2. Verify actual retail 151har/152har/153har .mdl 13-axis SAT + .wok + .git clearances & emit TOML:
  python tools/assets/build_harbinger_ghost_ship.py --check-mdl-clearances `
      --emit-toml tools/assets/harbinger_ghost_ship_fragment.toml
"""

from __future__ import annotations

import argparse
import json
import math
import os
import struct
import sys
import tempfile
import zlib
from dataclasses import dataclass
from pathlib import Path
from typing import Any

import numpy as np

REPO_ROOT = Path(__file__).resolve().parents[2]
DEFAULT_KOTOR_DIR = Path(
    r"C:\Program Files (x86)\Steam\steamapps\common\Knights of the Old Republic II"
)

# Walkable Odyssey BWM surface material IDs (engine/formats/src/bwm.rs)
WALKABLE_MATS = {1, 3, 4, 5, 6, 9, 10, 11, 12, 13, 14, 16, 17, 18, 19}

# Strictly forbidden rooms / modules (Wave 7B Track 11 VIP suites + 154har malachor_bridge.rs!)
FORBIDDEN_MODULES = {"154har"}
FORBIDDEN_ROOMS = {"152har17", "152har23", "152har24", "152har25"}
ALLOWED_MODULES = {"151har", "152har", "153har"}

# Known Wave 5 & Wave 7B existing pr_* placements in 151har/152har/153har (keep >= 2.8m clear!)
EXISTING_PR_PLACEMENTS: dict[str, list[tuple[float, float, str]]] = {
    "151har": [
        (26.13, 154.54, "w5_hull_rib_01w"),
        (42.13, 155.54, "w5_hull_rib_01e"),
        (52.44, 126.09, "w5_hull_rib_02"),
        (50.41, 66.64, "w5_hull_rib_16"),
        (48.81, 63.14, "w7b_hull_rib_16e"),
        (35.51, 55.44, "w7b_hull_rib_16w"),
    ],
    "152har": [
        (24.35, -36.60, "w5_kolto_36c"),
        (45.35, -36.60, "w5_kolto_36e"),
        (12.35, -36.60, "w5_kolto_36w"),
        (4.64, -15.79, "w5_hull_rib_30"),
        (78.33, -44.20, "w5_hull_rib_28"),
    ],
    "153har": [
        (87.71, 30.81, "w5_hull_rib_rr_n"),
        (87.71, 15.81, "w5_hull_rib_rr_s"),
        (60.86, -44.23, "w5_hull_rib_mm"),
        (96.81, 24.31, "w7b_hull_rib_rr"),
        (65.60, -3.20, "w7b_hull_rib_pp"),
        (53.38, 31.08, "w7b_hull_rib_oo"),
    ],
}


# ---------------------------------------------------------------------------
# Placement Specification (populated & verified via --check-mdl-clearances)
# ---------------------------------------------------------------------------

@dataclass(frozen=True)
class GhostPlacement:
    module: str
    room: str
    resref: str
    world_xyz: tuple[float, float, float]
    yaw_deg: float
    kind: str  # "engine" | "wall" | "floor" | "haze"
    note: str


# Tight GLB-local solid colliders [cx, cy, hx, hy, local_yaw_deg, z_min, z_max]
# Matched 1:1 to measured GLB AABBs; slim wall panels & walkable floor coolant haze keep colliders = []!
COLLIDERS_BY_RESREF: dict[str, tuple[tuple[float, float, float, float, float, float, float], ...]] = {
    "pr_har153_ion_turbine": ((0.00, 0.02, 1.06, 0.60, 0.0, 0.00, 2.52),),
    "pr_har153_coolant_manifold": ((0.00, -0.02, 0.87, 0.36, 0.0, 0.00, 2.38),),
    "pr_har153_relay_cabinet": ((-0.05, 0.02, 0.59, 0.28, 0.0, 0.00, 1.99),),
    "pr_har153_catwalk_stanchion": ((0.00, 0.00, 0.81, 0.17, 0.0, 0.00, 1.23),),
    "pr_har_ghost_duty_station": ((-0.02, -0.07, 0.72, 0.48, 0.0, 0.00, 1.42),),
    "pr_har_ghost_trooper_kit": ((0.00, 0.00, 0.41, 0.28, 0.0, 0.00, 0.78),),
    "pr_har_ghost_emerg_panel": (),
    "pr_har_ghost_coolant_haze": (),
}

# Cutscene camera & story-trigger keep-out zones (x, y, radius, label) verified from retail .git
CUTSCENE_TRIGGER_EXCLUSIONS: dict[str, list[tuple[float, float, float, str]]] = {
    "153har": [
        (102.30, 36.60, 3.8, "AttonFuelBanter_trigger"),
        (110.70, 39.60, 4.0, "TO_103PER_trigger"),
        (94.67, 34.30, 3.0, "cam_153harrr_1"),
        (106.58, 36.65, 3.0, "cam_153harrr_2"),
        (26.80, -1.90, 4.5, "Sion_Spawn_153harff"),
        (-1.50, -1.90, 4.5, "Sion_Kreia_fight_153harbb"),
        (36.80, -1.90, 3.5, "Sion_PC_hub_153hargg"),
    ],
    "151har": [
        (31.58, 157.56, 3.2, "cam_151har01_bridge"),
        (23.09, 44.69, 3.2, "cam_151har17"),
        (50.50, 120.50, 4.2, "Kreia_Banter_From101PER"),
    ],
    "152har": [
        (24.00, -27.50, 7.5, "medbay_sion_cutscene_w"),
        (33.00, -27.50, 7.5, "medbay_sion_cutscene_c"),
        (42.00, -27.50, 7.5, "medbay_sion_cutscene_e"),
    ],
}

# 42 Curated Placements: 22 in 153har Engine Bays + 10 in 151har Command Deck + 10 in 152har Crew Quarters
# (0 in 154har, 0 in VIP suites 152har17/23/24/25; all verified via 13-axis SAT against actual retail .mdl!)
PLACEMENTS: list[GhostPlacement] = [
    # === 153HAR: ENGINE BAYS & TURBINE DECK (22 placements) ===
    GhostPlacement("153har", "153harrr", "pr_har153_ion_turbine", (90.76, 19.76, -1.40), 180.0, "engine", "Main Engine Hall west balcony ion turbine"),
    GhostPlacement("153har", "153harrr", "pr_har153_coolant_manifold", (90.11, 28.21, -1.40), 0.0, "engine", "Main Engine Hall venting coolant riser"),
    GhostPlacement("153har", "153harrr", "pr_har153_catwalk_stanchion", (93.36, 28.21, -1.40), 0.0, "engine", "Main Engine Hall catwalk standby bollard N"),
    GhostPlacement("153har", "153harrr", "pr_har153_catwalk_stanchion", (97.91, 3.51, -1.40), -90.0, "engine", "Main Engine Hall catwalk standby bollard S"),
    GhostPlacement("153har", "153harrr", "pr_har153_relay_cabinet", (94.66, 2.86, -1.40), 90.0, "engine", "Main Engine Hall severed relay cabinet"),
    GhostPlacement("153har", "153harrr", "pr_har_ghost_coolant_haze", (88.16, 21.71, -1.40), -90.0, "haze", "Main Engine Hall creeping deck coolant haze"),
    GhostPlacement("153har", "153harqq", "pr_har153_catwalk_stanchion", (74.49, -42.56, -0.04), 90.0, "engine", "South Turbine Bay catwalk standby bollard"),
    GhostPlacement("153har", "153harqq", "pr_har153_coolant_manifold", (78.09, -47.51, -0.30), 90.0, "engine", "South Turbine Bay venting coolant riser"),
    GhostPlacement("153har", "153harqq", "pr_har_ghost_coolant_haze", (78.09, -43.91, -0.30), 90.0, "haze", "South Turbine Bay low coolant mist grate"),
    GhostPlacement("153har", "153hartt", "pr_har153_relay_cabinet", (77.72, -27.10, -0.30), 90.0, "engine", "Turbine dogleg severed power junction"),
    GhostPlacement("153har", "153hartt", "pr_har153_catwalk_stanchion", (77.72, -23.85, -0.30), 90.0, "engine", "Turbine dogleg catwalk standby bollard"),
    GhostPlacement("153har", "153hartt", "pr_har_ghost_emerg_panel", (78.37, -20.60, -0.30), 90.0, "wall", "Turbine dogleg dying emergency strip"),
    GhostPlacement("153har", "153harmm", "pr_har153_ion_turbine", (54.81, -27.53, 0.00), 180.0, "engine", "Reactor Deck auxiliary ion turbine"),
    GhostPlacement("153har", "153harmm", "pr_har153_coolant_manifold", (54.81, -24.28, 0.00), 0.0, "engine", "Reactor Deck coolant manifold riser"),
    GhostPlacement("153har", "153harmm", "pr_har_ghost_coolant_haze", (58.06, -27.53, 0.00), 0.0, "haze", "Reactor Deck floor vent coolant haze"),
    GhostPlacement("153har", "153haroo", "pr_har153_relay_cabinet", (53.88, 18.03, -0.05), 180.0, "engine", "Maintenance Bay blown relay cabinet"),
    GhostPlacement("153har", "153haroo", "pr_har_ghost_duty_station", (55.23, 27.93, 0.00), 180.0, "floor", "Maintenance Bay abandoned engineer duty station"),
    GhostPlacement("153har", "153harpp", "pr_har_ghost_trooper_kit", (61.75, -5.05, 0.18), 180.0, "floor", "Storage Bay abandoned Republic trooper helmet and pack"),
    GhostPlacement("153har", "153harcc", "pr_har_ghost_trooper_kit", (-4.14, 3.83, 0.00), 90.0, "floor", "Fore Engine north alcove abandoned trooper kit"),
    GhostPlacement("153har", "153hardd", "pr_har_ghost_emerg_panel", (-4.14, -8.77, 0.00), 90.0, "wall", "Fore Engine south alcove dying emergency panel"),
    GhostPlacement("153har", "153harjj", "pr_har_ghost_emerg_panel", (34.94, 17.88, 0.00), 90.0, "wall", "North engine corridor dying emergency strip"),
    GhostPlacement("153har", "153harll", "pr_har_ghost_emerg_panel", (34.94, -21.94, 0.00), 90.0, "wall", "South engine corridor dying emergency strip"),

    # === 151HAR: COMMAND DECK GHOST SHIP (10 placements) ===
    GhostPlacement("151har", "151har01", "pr_har_ghost_duty_station", (25.58, 144.14, 0.00), 0.0, "floor", "Bridge flank abandoned watch officer station"),
    GhostPlacement("151har", "151har01", "pr_har_ghost_trooper_kit", (29.48, 146.09, 0.00), 90.0, "floor", "Bridge perimeter left-behind trooper helmet and pack"),
    GhostPlacement("151har", "151har02", "pr_har_ghost_emerg_panel", (37.24, 114.04, 0.00), 90.0, "wall", "Command entry corridor dying emergency strip"),
    GhostPlacement("151har", "151har03", "pr_har_ghost_duty_station", (47.88, 105.91, 0.00), 90.0, "floor", "East security bay abandoned duty console"),
    GhostPlacement("151har", "151har07", "pr_har_ghost_trooper_kit", (3.50, 88.65, 0.00), 0.0, "floor", "Port command bay abandoned Republic trooper kit"),
    GhostPlacement("151har", "151har08", "pr_har_ghost_duty_station", (7.99, 67.13, 0.00), -90.0, "floor", "Port watch room abandoned duty station and tipped chair"),
    GhostPlacement("151har", "151har09", "pr_har_ghost_emerg_panel", (-0.13, 54.22, -0.23), 90.0, "wall", "Escape pod vestibule dying emergency strip"),
    GhostPlacement("151har", "151har13", "pr_har_ghost_emerg_panel", (22.85, 127.00, 0.17), 90.0, "wall", "Command corridor dying auxiliary conduit panel"),
    GhostPlacement("151har", "151har15", "pr_har_ghost_coolant_haze", (19.90, 53.94, -0.04), -90.0, "haze", "Command aft deck coolant vent haze"),
    GhostPlacement("151har", "151har16", "pr_har_ghost_duty_station", (37.76, 53.09, -0.04), 180.0, "floor", "Briefing room abandoned officer duty station"),

    # === 152HAR: CREW QUARTERS GHOST SHIP (10 placements; ZERO in VIP 152har17/23/24/25!) ===
    GhostPlacement("152har", "152har18", "pr_har_ghost_coolant_haze", (17.78, -14.64, -0.04), 0.0, "haze", "Crew concourse hub low deck coolant haze"),
    GhostPlacement("152har", "152har19", "pr_har_ghost_emerg_panel", (20.19, 38.32, -0.04), 90.0, "wall", "VIP wing approach dying emergency strip"),
    GhostPlacement("152har", "152har20", "pr_har_ghost_emerg_panel", (7.10, -42.85, -0.07), 90.0, "wall", "South crew spine dying emergency strip"),
    GhostPlacement("152har", "152har21", "pr_har_ghost_duty_station", (35.75, -10.62, 0.00), 0.0, "floor", "Main crew corridor abandoned security duty station"),
    GhostPlacement("152har", "152har21", "pr_har_ghost_coolant_haze", (48.75, -12.57, 0.00), 0.0, "haze", "Main crew corridor creeping floor coolant mist"),
    GhostPlacement("152har", "152har27", "pr_har_ghost_trooper_kit", (44.99, -40.25, 0.00), 0.0, "floor", "Aft crew spine abandoned trooper helmet beside bulkhead"),
    GhostPlacement("152har", "152har28", "pr_har_ghost_trooper_kit", (74.28, -37.90, 0.00), 90.0, "floor", "East crew bulkhead abandoned trooper helmet and pack"),
    GhostPlacement("152har", "152har29", "pr_har_ghost_emerg_panel", (-10.46, -37.64, -0.08), 90.0, "wall", "West crew corridor dying emergency strip"),
    GhostPlacement("152har", "152har32", "pr_har_ghost_duty_station", (3.60, -69.19, -0.08), 180.0, "floor", "Crew maintenance bay abandoned officer duty console"),
    GhostPlacement("152har", "152har36", "pr_har_ghost_trooper_kit", (-2.85, -28.35, -0.07), 90.0, "floor", "Medbay west perimeter left-behind trooper kit"),
]


# ---------------------------------------------------------------------------
# Pure-Python PNG Encoder, Procedural Noise & Full Canon Aurebesh Rasterizer
# ---------------------------------------------------------------------------

def _png_chunk(tag: bytes, data: bytes) -> bytes:
    crc = zlib.crc32(tag + data) & 0xFFFFFFFF
    return struct.pack(">I", len(data)) + tag + data + struct.pack(">I", crc)


def save_png(path: Path, arr: np.ndarray) -> None:
    path.parent.mkdir(parents=True, exist_ok=True)
    if arr.dtype != np.uint8:
        u8 = np.clip(np.rint(arr * 255.0), 0, 255).astype(np.uint8)
    else:
        u8 = arr
    h, w, c = u8.shape
    assert c in (3, 4), f"expected 3 or 4 channels, got {c}"
    color_type = 6 if c == 4 else 2
    raw = np.concatenate(
        [np.zeros((h, 1), dtype=np.uint8), u8.reshape(h, w * c)],
        axis=1,
    ).tobytes()
    ihdr = struct.pack(">IIBBBBB", w, h, 8, color_type, 0, 0, 0)
    idat = zlib.compress(raw, level=9)
    with path.open("wb") as f:
        f.write(b"\x89PNG\r\n\x1a\n")
        f.write(_png_chunk(b"IHDR", ihdr))
        f.write(_png_chunk(b"IDAT", idat))
        f.write(_png_chunk(b"IEND", b""))


def fbm(h: int, w: int, seed: int, octaves: int = 4) -> np.ndarray:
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


def brushed_noise(h: int, w: int, seed: int, horiz: bool = True) -> np.ndarray:
    base = fbm(h, w, seed, octaves=4)
    axis = 1 if horiz else 0
    shifts = (-10, -6, -3, -1, 0, 1, 3, 6, 10)
    return np.mean(np.stack([np.roll(base, k, axis=axis) for k in shifts]), axis=0)


def height_to_normal(height: np.ndarray, strength: float = 2.8) -> np.ndarray:
    gx = (np.roll(height, -1, axis=1) - np.roll(height, 1, axis=1)) * 0.5 * strength
    gy = (np.roll(height, -1, axis=0) - np.roll(height, 1, axis=0)) * 0.5 * strength
    nx, ny, nz = -gx, -gy, np.ones_like(height)
    inv = 1.0 / np.sqrt(nx * nx + ny * ny + nz * nz + 1e-8)
    return np.clip(
        np.stack([nx * inv * 0.5 + 0.5, ny * inv * 0.5 + 0.5, nz * inv * 0.5 + 0.5], axis=-1),
        0.0,
        1.0,
    ).astype(np.float32)


def _draw_seg(
    canvas: np.ndarray,
    xx: np.ndarray,
    yy: np.ndarray,
    p0: tuple[float, float],
    p1: tuple[float, float],
    half_w: float,
    softness: float = 0.35,
) -> None:
    vx, vy = p1[0] - p0[0], p1[1] - p0[1]
    l2 = vx * vx + vy * vy + 1e-8
    t = np.clip(((xx - p0[0]) * vx + (yy - p0[1]) * vy) / l2, 0.0, 1.0)
    dx = xx - (p0[0] + t * vx)
    dy = yy - (p0[1] + t * vy)
    d = np.sqrt(dx * dx + dy * dy)
    val = np.clip((half_w - d) / (half_w * softness + 1e-4), 0.0, 1.0)
    np.maximum(canvas, val, out=canvas)


# Complete 26-letter Canon 3951 BBY Aurebesh vector glyphs (ZERO English/Arabic digits!)
AUREBESH: dict[str, list[tuple[tuple[float, float], tuple[float, float]]]] = {
    "A": [((0.12, 0.88), (0.86, 0.62)), ((0.86, 0.62), (0.12, 0.14)), ((0.12, 0.66), (0.56, 0.52)), ((0.12, 0.36), (0.56, 0.48))],
    "B": [((0.18, 0.86), (0.82, 0.86)), ((0.18, 0.14), (0.82, 0.14)), ((0.18, 0.86), (0.28, 0.50)), ((0.28, 0.50), (0.18, 0.14)), ((0.82, 0.86), (0.72, 0.50)), ((0.72, 0.50), (0.82, 0.14))],
    "C": [((0.16, 0.86), (0.84, 0.86)), ((0.16, 0.14), (0.84, 0.14)), ((0.16, 0.86), (0.50, 0.50)), ((0.50, 0.50), (0.16, 0.14))],
    "D": [((0.14, 0.16), (0.86, 0.16)), ((0.86, 0.16), (0.50, 0.86)), ((0.14, 0.84), (0.50, 0.84))],
    "E": [((0.16, 0.86), (0.16, 0.14)), ((0.16, 0.86), (0.84, 0.86)), ((0.16, 0.52), (0.64, 0.52)), ((0.64, 0.52), (0.84, 0.14))],
    "F": [((0.16, 0.86), (0.84, 0.86)), ((0.84, 0.86), (0.84, 0.14)), ((0.16, 0.50), (0.62, 0.50)), ((0.16, 0.14), (0.58, 0.14))],
    "G": [((0.14, 0.86), (0.86, 0.86)), ((0.86, 0.86), (0.86, 0.14)), ((0.86, 0.14), (0.14, 0.14)), ((0.14, 0.14), (0.52, 0.54))],
    "H": [((0.16, 0.86), (0.84, 0.86)), ((0.16, 0.14), (0.84, 0.14)), ((0.16, 0.50), (0.84, 0.50)), ((0.50, 0.86), (0.50, 0.50))],
    "I": [((0.42, 0.86), (0.42, 0.14)), ((0.42, 0.86), (0.72, 0.62))],
    "J": [((0.18, 0.86), (0.82, 0.86)), ((0.82, 0.86), (0.48, 0.14)), ((0.18, 0.14), (0.48, 0.14))],
    "K": [((0.16, 0.86), (0.84, 0.86)), ((0.16, 0.86), (0.16, 0.14)), ((0.16, 0.14), (0.84, 0.14)), ((0.84, 0.54), (0.42, 0.54))],
    "L": [((0.16, 0.86), (0.16, 0.14)), ((0.16, 0.14), (0.84, 0.14)), ((0.60, 0.86), (0.84, 0.54))],
    "M": [((0.14, 0.86), (0.14, 0.14)), ((0.14, 0.14), (0.86, 0.86)), ((0.86, 0.86), (0.86, 0.14))],
    "N": [((0.16, 0.14), (0.50, 0.86)), ((0.50, 0.86), (0.84, 0.14)), ((0.50, 0.52), (0.84, 0.52))],
    "O": [((0.16, 0.14), (0.16, 0.64)), ((0.16, 0.64), (0.50, 0.86)), ((0.50, 0.86), (0.84, 0.64)), ((0.84, 0.64), (0.84, 0.14)), ((0.16, 0.14), (0.84, 0.14))],
    "P": [((0.16, 0.86), (0.16, 0.14)), ((0.16, 0.86), (0.84, 0.86)), ((0.84, 0.86), (0.84, 0.44)), ((0.54, 0.44), (0.84, 0.44))],
    "Q": [((0.16, 0.86), (0.84, 0.86)), ((0.84, 0.86), (0.50, 0.14)), ((0.16, 0.86), (0.16, 0.42))],
    "R": [((0.16, 0.86), (0.84, 0.86)), ((0.16, 0.86), (0.16, 0.14)), ((0.84, 0.86), (0.52, 0.46))],
    "S": [((0.16, 0.86), (0.84, 0.86)), ((0.84, 0.86), (0.16, 0.14)), ((0.52, 0.14), (0.84, 0.14))],
    "T": [((0.16, 0.86), (0.84, 0.86)), ((0.50, 0.86), (0.20, 0.14)), ((0.50, 0.86), (0.80, 0.14))],
    "U": [((0.16, 0.86), (0.16, 0.14)), ((0.16, 0.14), (0.84, 0.14)), ((0.84, 0.14), (0.84, 0.86)), ((0.50, 0.86), (0.50, 0.46))],
    "V": [((0.16, 0.86), (0.50, 0.14)), ((0.50, 0.14), (0.84, 0.86)), ((0.16, 0.86), (0.42, 0.86))],
    "W": [((0.16, 0.86), (0.84, 0.86)), ((0.84, 0.86), (0.84, 0.14)), ((0.84, 0.14), (0.16, 0.14)), ((0.16, 0.14), (0.16, 0.86))],
    "X": [((0.50, 0.86), (0.16, 0.14)), ((0.50, 0.86), (0.84, 0.14)), ((0.16, 0.14), (0.84, 0.14)), ((0.50, 0.86), (0.50, 0.44))],
    "Y": [((0.16, 0.86), (0.16, 0.44)), ((0.16, 0.44), (0.50, 0.14)), ((0.50, 0.14), (0.84, 0.44)), ((0.84, 0.44), (0.84, 0.86)), ((0.50, 0.14), (0.50, 0.62))],
    "Z": [((0.16, 0.86), (0.84, 0.86)), ((0.84, 0.86), (0.84, 0.50)), ((0.84, 0.50), (0.16, 0.50)), ((0.16, 0.50), (0.50, 0.14))],
}


def render_aurebesh_text(
    h: int,
    w: int,
    text: str,
    x0: float,
    x1: float,
    y0: float,
    y1: float,
    stroke: float = 0.007,
) -> np.ndarray:
    yy, xx = np.mgrid[0:h, 0:w].astype(np.float32)
    yy = 1.0 - (yy / h)
    xx /= w
    canvas = np.zeros((h, w), dtype=np.float32)
    chars = [ch.upper() for ch in text]
    n = max(len(chars), 1)
    cw = (x1 - x0) / n
    for i, ch in enumerate(chars):
        if ch == " " or ch not in AUREBESH:
            continue
        bx0 = x0 + i * cw + cw * 0.12
        bx1 = x0 + (i + 1) * cw - cw * 0.12
        for (ax, ay), (bx, by) in AUREBESH[ch]:
            p0 = (bx0 + ax * (bx1 - bx0), y0 + ay * (y1 - y0))
            p1 = (bx0 + bx * (bx1 - bx0), y0 + by * (y1 - y0))
            _draw_seg(canvas, xx, yy, p0, p1, stroke)
    return canvas


# ---------------------------------------------------------------------------
# Retail 151har / 152har / 153har .lyt / .git / .wok / .mdl 13-Axis SAT Validator
# ---------------------------------------------------------------------------

def _read_rim(path: Path) -> dict[tuple[str, int], bytes]:
    raw = path.read_bytes()
    cnt, off_key = struct.unpack_from("<II", raw, 12)
    out: dict[tuple[str, int], bytes] = {}
    for i in range(cnt):
        o = off_key + i * 32
        rr = raw[o : o + 16].split(b"\0", 1)[0].decode("ascii", "ignore").lower()
        rt, _, _rid, ro, rs = struct.unpack_from("<HHIII", raw, o + 16)
        out[(rr, rt)] = raw[ro : ro + rs]
    return out


def _load_chitin_har(kotor_dir: Path):
    raw = (kotor_dir / "chitin.key").read_bytes()
    bif_cnt, key_cnt, off_file, off_key = struct.unpack_from("<4I", raw, 8)
    bifs: list[Path] = []
    for i in range(bif_cnt):
        _, no, ns, _ = struct.unpack_from("<IIHH", raw, off_file + i * 12)
        nm = raw[no : no + ns].split(b"\0", 1)[0].decode("ascii", "ignore").replace("\\", os.sep)
        bifs.append(kotor_dir / nm)
    idx: dict[tuple[str, int], tuple[int, int]] = {}
    for i in range(key_cnt):
        o = off_key + i * 22
        rr = raw[o : o + 16].split(b"\0", 1)[0].decode("ascii", "ignore").lower()
        rt, rid = struct.unpack_from("<HI", raw, o + 16)
        if rr.startswith(("151har", "152har", "153har")):
            idx[(rr, rt)] = (rid >> 20, rid & 0xFFFFF)
    cache: dict[int, tuple[bytes, dict[int, tuple[int, int]]]] = {}

    def get_bif(rr: str, rt: int) -> bytes | None:
        hit = idx.get((rr.lower(), rt))
        if not hit:
            return None
        bi, ri = hit
        if bi not in cache:
            b = bifs[bi].read_bytes()
            vc, _, vt = struct.unpack_from("<III", b, 8)
            ents: dict[int, tuple[int, int]] = {}
            for j in range(vc):
                eid, ro, rs, _ = struct.unpack_from("<4I", b, vt + j * 16)
                ents[eid & 0xFFFFF] = (ro, rs)
            cache[bi] = (b, ents)
        b, ents = cache[bi]
        if ri not in ents:
            return None
        ro, rs = ents[ri]
        return b[ro : ro + rs]

    return get_bif


def _parse_gff(data: bytes) -> dict[str, Any]:
    s_off, _sc, f_off, _fc, l_off, _lc, fd_off, _fdc, fi_off, _fic, li_off, _lic = struct.unpack_from("<12I", data, 8)

    def read_label(li: int) -> str:
        return data[l_off + li * 16 : l_off + (li + 1) * 16].split(b"\0", 1)[0].decode("ascii", "ignore")

    def read_struct(si: int) -> dict[str, Any]:
        so = s_off + si * 12
        _tid, fdo, fcnt = struct.unpack_from("<3I", data, so)
        out: dict[str, Any] = {}
        f_idxs = [fdo] if fcnt == 1 else list(struct.unpack_from(f"<{fcnt}I", data, fi_off + fdo))
        for fi in f_idxs:
            fo = f_off + fi * 12
            ft, li, dv = struct.unpack_from("<3I", data, fo)
            lbl = read_label(li)
            if ft in (0, 1, 2, 3, 4, 5):
                out[lbl] = dv
            elif ft == 8:
                out[lbl] = struct.unpack("<f", struct.pack("<I", dv))[0]
            elif ft == 10:
                sz = struct.unpack_from("<I", data, fd_off + dv)[0]
                out[lbl] = data[fd_off + dv + 4 : fd_off + dv + 4 + sz].decode("latin1", "ignore")
            elif ft == 11:
                sz = data[fd_off + dv]
                out[lbl] = data[fd_off + dv + 1 : fd_off + dv + 1 + sz].decode("ascii", "ignore")
            elif ft == 14:
                out[lbl] = read_struct(dv)
            elif ft == 15:
                lcnt = struct.unpack_from("<I", data, li_off + dv)[0]
                sids = struct.unpack_from(f"<{lcnt}I", data, li_off + dv + 4)
                out[lbl] = [read_struct(sid) for sid in sids]
        return out

    return read_struct(0)


def _parse_lyt(text: str) -> dict[str, tuple[float, float, float]]:
    rooms: dict[str, tuple[float, float, float]] = {}
    lines = text.splitlines()
    for i, ln in enumerate(lines):
        toks = ln.strip().split()
        if toks and toks[0].lower() == "roomcount":
            cnt = int(toks[1])
            for j in range(1, cnt + 1):
                rt = lines[i + j].strip().split()
                rooms[rt[0].lower()] = (float(rt[1]), float(rt[2]), float(rt[3]))
            break
    return rooms


def _parse_wok(data: bytes) -> list[tuple[tuple[float, float, float], tuple[float, float, float], tuple[float, float, float], int]]:
    vc, vo, fc, fo, mo = struct.unpack_from("<5I", data, 72)
    verts = [struct.unpack_from("<3f", data, vo + i * 12) for i in range(vc)]
    tris = []
    for i in range(fc):
        i0, i1, i2 = struct.unpack_from("<3I", data, fo + i * 12)
        mat = struct.unpack_from("<I", data, mo + i * 4)[0]
        tris.append((verts[i0], verts[i1], verts[i2], mat))
    return tris


def _wok_query(wtris: list, wx: float, wy: float) -> tuple[float, bool] | None:
    def s(p1: tuple[float, float], p2: tuple[float, float, float], p3: tuple[float, float, float]) -> float:
        return (p1[0] - p3[0]) * (p2[1] - p3[1]) - (p2[0] - p3[0]) * (p1[1] - p3[1])

    for a, b, c, mat in wtris:
        d1 = s((wx, wy), a, b)
        d2 = s((wx, wy), b, c)
        d3 = s((wx, wy), c, a)
        if (d1 < -1e-6 or d2 < -1e-6 or d3 < -1e-6) and (d1 > 1e-6 or d2 > 1e-6 or d3 > 1e-6):
            continue
        det = (b[1] - c[1]) * (a[0] - c[0]) + (c[0] - b[0]) * (a[1] - c[1])
        if abs(det) < 1e-8:
            continue
        l1 = ((b[1] - c[1]) * (wx - c[0]) + (c[0] - b[0]) * (wy - c[1])) / det
        l2 = ((c[1] - a[1]) * (wx - c[0]) + (a[0] - c[0]) * (wy - c[1])) / det
        z = l1 * a[2] + l2 * b[2] + (1.0 - l1 - l2) * c[2]
        return (z, mat in WALKABLE_MATS)
    return None


def _read_mdl_tris(raw_m: bytes, origin: tuple[float, float, float]) -> np.ndarray:
    if not raw_m or len(raw_m) < 92:
        return np.zeros((0, 3, 3), dtype=np.float64)
    binary, mdl_size, _ = struct.unpack_from("<III", raw_m, 0)
    if binary != 0:
        return np.zeros((0, 3, 3), dtype=np.float64)
    data = raw_m[12 : 12 + mdl_size]
    is_k1 = struct.unpack_from("<I", data, 0)[0] == 0x413670
    root_at = struct.unpack_from("<I", data, 40)[0]

    def qmat(w: float, x: float, y: float, z: float) -> np.ndarray:
        n = math.sqrt(w * w + x * x + y * y + z * z)
        if n < 1e-8:
            return np.eye(3, dtype=np.float64)
        w, x, y, z = w / n, x / n, y / n, z / n
        return np.array(
            [
                [1 - 2 * (y * y + z * z), 2 * (x * y - z * w), 2 * (x * z + y * w)],
                [2 * (x * y + z * w), 1 - 2 * (x * x + z * z), 2 * (y * z - x * w)],
                [2 * (x * z - y * w), 2 * (y * z + x * w), 1 - 2 * (x * x + y * y)],
            ],
            dtype=np.float64,
        )

    out: list[np.ndarray] = []
    seen: set[int] = set()
    root_m = np.eye(4, dtype=np.float64)
    root_m[:3, 3] = origin
    stack = [(root_at, root_m)]
    while stack:
        at, pm = stack.pop()
        if at == 0 or at in seen or at + 0x50 > len(data):
            continue
        seen.add(at)
        flags = struct.unpack_from("<H", data, at)[0]
        pos = struct.unpack_from("<3f", data, at + 0x10)
        quat = struct.unpack_from("<4f", data, at + 0x1C)
        ch_at, ch_cnt, _ = struct.unpack_from("<III", data, at + 0x2C)
        loc = np.eye(4, dtype=np.float64)
        loc[:3, :3] = qmat(*quat)
        loc[:3, 3] = pos
        wm = pm @ loc
        for ci in range(ch_cnt - 1, -1, -1):
            stack.append((struct.unpack_from("<I", data, ch_at + ci * 4)[0], wm))
        if (flags & 0x20) and not (flags & 0x200):
            body = at + 0x50
            faces_at, face_cnt, _ = struct.unpack_from("<III", data, body + 0x08)
            vc = struct.unpack_from("<H", data, body + 0x130)[0]
            bg = data[body + 0x136] != 0
            render = data[body + 0x139] != 0
            verts_at = struct.unpack_from("<I", data, body + (0x148 if is_k1 else 0x150))[0]
            if bg or not render or vc == 0 or face_cnt == 0 or verts_at == 0 or faces_at == 0:
                continue
            if verts_at + vc * 12 > len(data) or faces_at + face_cnt * 32 > len(data):
                continue
            vs = np.frombuffer(data, dtype="<f4", count=vc * 3, offset=verts_at).reshape(vc, 3).astype(np.float64)
            wvs = vs @ wm[:3, :3].T + wm[:3, 3]
            f_arr = np.frombuffer(data, dtype=np.uint8, count=face_cnt * 32, offset=faces_at).reshape(face_cnt, 32)
            idx = np.frombuffer(f_arr[:, 26:32].tobytes(), dtype="<u2").reshape(face_cnt, 3)
            ok = (idx[:, 0] < vc) & (idx[:, 1] < vc) & (idx[:, 2] < vc)
            if np.any(ok):
                out.append(wvs[idx[ok]])
    return np.concatenate(out, axis=0) if out else np.zeros((0, 3, 3), dtype=np.float64)


def sat_tri_aabb_count(tris: np.ndarray, half: np.ndarray) -> int:
    """Exact vectorized 13-axis Separating Axis Theorem triangle-vs-AABB intersection count."""
    if len(tris) == 0:
        return 0
    v0, v1, v2 = tris[:, 0, :], tris[:, 1, :], tris[:, 2, :]
    hx, hy, hz = float(half[0]), float(half[1]), float(half[2])
    tmin = np.minimum(np.minimum(v0, v1), v2)
    tmax = np.maximum(np.maximum(v0, v1), v2)
    mask = (
        (tmin[:, 0] <= hx) & (tmax[:, 0] >= -hx)
        & (tmin[:, 1] <= hy) & (tmax[:, 1] >= -hy)
        & (tmin[:, 2] <= hz) & (tmax[:, 2] >= -hz)
    )
    idx = np.nonzero(mask)[0]
    if len(idx) == 0:
        return 0
    v0, v1, v2 = v0[idx], v1[idx], v2[idx]
    e0, e1, e2 = v1 - v0, v2 - v1, v0 - v2
    n = np.cross(e0, e1)
    ok = np.abs(np.sum(n * v0, axis=1)) <= (hx * np.abs(n[:, 0]) + hy * np.abs(n[:, 1]) + hz * np.abs(n[:, 2]))
    for e in (e0, e1, e2):
        for p0, p1, p2, r in (
            (
                -e[:, 2] * v0[:, 1] + e[:, 1] * v0[:, 2],
                -e[:, 2] * v1[:, 1] + e[:, 1] * v1[:, 2],
                -e[:, 2] * v2[:, 1] + e[:, 1] * v2[:, 2],
                hy * np.abs(e[:, 2]) + hz * np.abs(e[:, 1]),
            ),
            (
                e[:, 2] * v0[:, 0] - e[:, 0] * v0[:, 2],
                e[:, 2] * v1[:, 0] - e[:, 0] * v1[:, 2],
                e[:, 2] * v2[:, 0] - e[:, 0] * v2[:, 2],
                hx * np.abs(e[:, 2]) + hz * np.abs(e[:, 0]),
            ),
            (
                -e[:, 1] * v0[:, 0] + e[:, 0] * v0[:, 1],
                -e[:, 1] * v1[:, 0] + e[:, 0] * v1[:, 1],
                -e[:, 1] * v2[:, 0] + e[:, 0] * v2[:, 1],
                hx * np.abs(e[:, 1]) + hy * np.abs(e[:, 0]),
            ),
        ):
            ok &= (np.minimum(np.minimum(p0, p1), p2) <= r) & (np.maximum(np.maximum(p0, p1), p2) >= -r)
    return int(np.sum(ok))


def _read_glb_aabb(glb_path: Path) -> tuple[np.ndarray, np.ndarray]:
    raw = glb_path.read_bytes()
    assert raw[:4] == b"glTF", f"invalid GLB: {glb_path}"
    jlen = struct.unpack_from("<I", raw, 12)[0]
    gdoc = json.loads(raw[20 : 20 + jlen].decode("utf-8"))
    mn = np.array([1e9, 1e9, 1e9], dtype=np.float64)
    mx = np.array([-1e9, -1e9, -1e9], dtype=np.float64)
    for m in gdoc.get("meshes", []):
        for pr in m.get("primitives", []):
            acc = gdoc["accessors"][pr["attributes"]["POSITION"]]
            mn = np.minimum(mn, acc["min"])
            mx = np.maximum(mx, acc["max"])
    return mn, mx


def verify_mdl_clearances(pack_dir: Path, kotor_dir: Path) -> dict[str, dict[str, tuple[float, float, float]]]:
    """
    Hard Entry #129 + #147 verifier:
      1. Enforces 154har & VIP rooms 152har17/23/24/25 strictly excluded.
      2. Enforces 0 actual retail .mdl triangle intersections (13-axis SAT, +0.06m floor-rest tolerance only).
      3. Enforces walkable .wok grounding (dz <= 0.03m) and unblocked corridor flow (at least 1.35m clear ahead).
      4. Enforces clearance from retail .git doors, placeables, waypoints, creatures, Wave 5/7B props & siblings.
    Returns {module: {room: room_origin}} for exact room-relative TOML emission.
    """
    assert PLACEMENTS, "PLACEMENTS is empty"
    get_bif = _load_chitin_har(kotor_dir)

    mod_rooms: dict[str, dict[str, tuple[float, float, float]]] = {}
    mod_git: dict[str, dict[str, list[tuple[str, float, float, float]]]] = {}
    room_woks: dict[tuple[str, str], list] = {}
    room_mdls: dict[tuple[str, str], np.ndarray] = {}

    for mod in sorted(ALLOWED_MODULES):
        rim_main = _read_rim(kotor_dir / "Modules" / f"{mod}.rim")
        rim_s = _read_rim(kotor_dir / "Modules" / f"{mod}_s.rim")
        lyt_b = next((v for (_rr, rt), v in rim_main.items() if rt == 3000), None) or get_bif(mod, 3000)
        assert lyt_b is not None, f"missing {mod}.lyt"
        mod_rooms[mod] = _parse_lyt(lyt_b.decode("ascii", "ignore"))
        git_b = next((v for (_rr, rt), v in rim_main.items() if rt == 2023), None) or next(
            (v for (_rr, rt), v in rim_s.items() if rt == 2023), None
        )
        assert git_b is not None, f"missing {mod}.git"
        git = _parse_gff(git_b)
        mod_git[mod] = {
            "door": [(d.get("Tag", ""), float(d.get("X", 0.0)), float(d.get("Y", 0.0)), float(d.get("Z", 0.0))) for d in git.get("Door List", [])],
            "placeable": [(p.get("TemplateResRef", ""), float(p.get("X", 0.0)), float(p.get("Y", 0.0)), float(p.get("Z", 0.0))) for p in git.get("Placeable List", [])],
            "waypoint": [(w.get("Tag", ""), float(w.get("XPosition", 0.0)), float(w.get("YPosition", 0.0)), float(w.get("ZPosition", 0.0))) for w in git.get("WaypointList", [])],
            "creature": [(c.get("TemplateResRef", ""), float(c.get("XPosition", 0.0)), float(c.get("YPosition", 0.0)), float(c.get("ZPosition", 0.0))) for c in git.get("Creature List", [])],
        }

    glb_bounds: dict[str, tuple[np.ndarray, np.ndarray]] = {}
    # Load EVERY room's .mdl triangles in each module so SAT checks catch even adjacent-room overlaps!
    mod_all_mdls: dict[str, np.ndarray] = {}
    for mod in sorted(ALLOWED_MODULES):
        all_t: list[np.ndarray] = []
        for rname, rorg in mod_rooms[mod].items():
            mb = get_bif(rname, 2002)
            if mb is not None:
                t = _read_mdl_tris(mb, rorg)
                if len(t) > 0:
                    all_t.append(t)
        mod_all_mdls[mod] = np.concatenate(all_t, axis=0) if all_t else np.zeros((0, 3, 3), dtype=np.float64)

    for p in PLACEMENTS:
        assert p.module in ALLOWED_MODULES and p.module not in FORBIDDEN_MODULES, f"forbidden module: {p.module}"
        assert p.room not in FORBIDDEN_ROOMS, f"forbidden VIP room: {p.room}"
        assert p.room in mod_rooms[p.module], f"unknown room {p.room} in {p.module}"
        if p.resref not in glb_bounds:
            glb_path = pack_dir / "models" / f"{p.resref}.glb"
            assert glb_path.is_file(), f"missing GLB: {glb_path}"
            glb_bounds[p.resref] = _read_glb_aabb(glb_path)
        key = (p.module, p.room)
        if key not in room_woks:
            wb = get_bif(p.room, 2016)
            assert wb is not None, f"missing wok for {p.room}"
            room_woks[key] = _parse_wok(wb)
            room_mdls[key] = mod_all_mdls[p.module]

    total_mdl_hits = 0
    max_dz = 0.0
    min_door = 99.0
    min_plc = 99.0
    min_wp = 99.0
    min_crea = 99.0
    min_ex = 99.0
    min_sib = 99.0

    for idx, p in enumerate(PLACEMENTS):
        wx, wy, wz = p.world_xyz
        key = (p.module, p.room)
        wtris = room_woks[key]
        mtris = room_mdls[key]
        mn, mx = glb_bounds[p.resref]

        # 1. Walkmesh grounding check at center + 4 footprint corners (strictly walkable!)
        wq = _wok_query(wtris, wx, wy)
        assert wq is not None and wq[1], f"{p.module}/{p.room} #{idx:02d} {p.resref} center ({wx:.2f},{wy:.2f}) not on walkable .wok!"
        dz = abs(wz - wq[0])
        max_dz = max(max_dz, dz)
        assert dz <= 0.03, f"{p.module}/{p.room} #{idx:02d} {p.resref} floor Z mismatch: dz={dz:.3f}m (wz={wz:.2f}, wok_z={wq[0]:.2f})"

        # Verify all 4 footprint corners rest cleanly on walkable .wok floor (no pit overhang!)
        yr_c = math.radians(p.yaw_deg)
        cm_c, sm_c = math.cos(yr_c), math.sin(yr_c)
        for cx_k in (float(mn[0]) * 0.85, float(mx[0]) * 0.85):
            for cy_k in (float(mn[1]) * 0.85, float(mx[1]) * 0.85):
                kx = wx + cm_c * cx_k - sm_c * cy_k
                ky = wy + sm_c * cx_k + cm_c * cy_k
                kq = _wok_query(wtris, kx, ky)
                assert kq is not None and kq[1] and abs(kq[0] - wz) <= 0.12, (
                    f"{p.module}/{p.room} #{idx:02d} {p.resref} footprint corner ({kx:.2f},{ky:.2f}) off walkable floor!"
                )

        # Verify walkable corridor flow directly in front of prop (1.10m forward along -Y local -> (sin(yaw), -cos(yaw)))
        if p.kind != "haze":
            yr = math.radians(p.yaw_deg)
            fx, fy = math.sin(yr), -math.cos(yr)
            front_dist = max(abs(float(mn[1])), abs(float(mx[1]))) + 1.05
            fq = _wok_query(wtris, wx + fx * front_dist, wy + fy * front_dist)
            assert fq is not None and fq[1], (
                f"{p.module}/{p.room} #{idx:02d} {p.resref} blocks walkable corridor ahead at "
                f"({wx + fx * front_dist:.2f},{wy + fy * front_dist:.2f})!"
            )

        # 2. Exact 13-axis SAT triangle intersection test against ACTUAL retail room .mdl!
        # Floor-rest lift +0.06m ONLY when mn[2] < 0.08m; walls/ceilings/ribs/beams = 0.00m tolerance!
        z0 = float(mn[2]) + (0.06 if float(mn[2]) < 0.08 else 0.0)
        z1 = float(mx[2])
        ctr_loc = np.array([(mn[0] + mx[0]) * 0.5, (mn[1] + mx[1]) * 0.5, (z0 + z1) * 0.5], dtype=np.float64)
        half = np.array([(mx[0] - mn[0]) * 0.5, (mx[1] - mn[1]) * 0.5, (z1 - z0) * 0.5], dtype=np.float64)
        yr_m = math.radians(p.yaw_deg)
        cm, sm = math.cos(yr_m), math.sin(yr_m)
        rmat = np.array([[cm, -sm, 0.0], [sm, cm, 0.0], [0.0, 0.0, 1.0]], dtype=np.float64)
        ctr_w = np.array([wx, wy, wz], dtype=np.float64) + rmat @ ctr_loc
        t_loc = (mtris - ctr_w) @ rmat
        hits = sat_tri_aabb_count(t_loc, half)
        total_mdl_hits += hits
        assert hits == 0, (
            f"{p.module}/{p.room} #{idx:02d} {p.resref} ({wx:.2f},{wy:.2f},{wz:.2f}) yaw={p.yaw_deg:.1f} "
            f"clips {hits} actual retail .mdl triangles!"
        )

        # 3. Entity & sibling clearances
        objs = mod_git[p.module]
        dd = min([math.hypot(wx - x, wy - y) for _, x, y, _ in objs["door"]] + [99.0])
        dp = min([math.hypot(wx - x, wy - y) for _, x, y, _ in objs["placeable"]] + [99.0])
        dw = min([math.hypot(wx - x, wy - y) for _, x, y, _ in objs["waypoint"]] + [99.0])
        dc = min([math.hypot(wx - x, wy - y) for _, x, y, _ in objs["creature"]] + [99.0])
        dx = min([math.hypot(wx - x, wy - y) for x, y, _ in EXISTING_PR_PLACEMENTS[p.module]] + [99.0])
        ds = min(
            [
                math.hypot(wx - o.world_xyz[0], wy - o.world_xyz[1])
                for j, o in enumerate(PLACEMENTS)
                if j != idx and o.module == p.module
            ]
            + [99.0]
        )

        min_door = min(min_door, dd)
        min_plc = min(min_plc, dp)
        min_wp = min(min_wp, dw)
        min_crea = min(min_crea, dc)
        min_ex = min(min_ex, dx)
        min_sib = min(min_sib, ds)

        door_req = 2.6 if p.kind in ("wall", "haze") else 3.2
        plc_req = 1.6 if p.kind in ("wall", "haze") else 1.85
        wp_req = 1.6 if p.kind in ("wall", "haze") else 2.2
        assert dd >= door_req, f"{p.module}/{p.room} #{idx:02d} {p.resref} too close to door: {dd:.2f}m < {door_req}m"
        assert dp >= plc_req, f"{p.module}/{p.room} #{idx:02d} {p.resref} too close to placeable: {dp:.2f}m < {plc_req}m"
        assert dw >= wp_req, f"{p.module}/{p.room} #{idx:02d} {p.resref} too close to waypoint: {dw:.2f}m < {wp_req}m"
        assert dc >= 2.5, f"{p.module}/{p.room} #{idx:02d} {p.resref} too close to creature: {dc:.2f}m < 2.5m"
        assert dx >= 2.8, f"{p.module}/{p.room} #{idx:02d} {p.resref} too close to existing Wave 5/7B prop: {dx:.2f}m < 2.8m"
        assert ds >= 2.6, f"{p.module}/{p.room} #{idx:02d} {p.resref} too close to sibling placement: {ds:.2f}m < 2.6m"
        for ex_x, ex_y, ex_r, ex_lbl in CUTSCENE_TRIGGER_EXCLUSIONS[p.module]:
            d_ex = math.hypot(wx - ex_x, wy - ex_y)
            assert d_ex >= ex_r, (
                f"{p.module}/{p.room} #{idx:02d} {p.resref} intrudes on {ex_lbl}: {d_ex:.2f}m < {ex_r:.1f}m"
            )

    print(
        f"[MDL 13-AXIS SAT + WOK CLEARANCE PASS] Verified {len(PLACEMENTS)} placements across "
        f"151har/152har(non-VIP)/153har (0 in 154har, 0 in 152har17/23/24/25): "
        f"mdl_hits={total_mdl_hits}, max_dz={max_dz:.3f}m, min_door={min_door:.2f}m, "
        f"min_plc={min_plc:.2f}m, min_wp={min_wp:.2f}m, min_crea={min_crea:.2f}m, "
        f"min_existing={min_ex:.2f}m, min_sibling={min_sib:.2f}m!"
    )
    return mod_rooms


def emit_fragment_toml(out_path: Path, mod_rooms: dict[str, dict[str, tuple[float, float, float]]]) -> None:
    lines = [
        "# ==============================================================================",
        "# Wave 7C Track 13 (Entry #147): 153har Engine Bays & Ship-Wide Harbinger",
        "# \"Ghost Ship\" Overhaul (151har, 152har non-VIP, 153har; 154har EXCLUDED).",
        "#",
        "# Verified via 13-axis SAT against ACTUAL retail binary .mdl triangles + .wok +",
        "# .git (doors, placeables, waypoints, creatures) + Wave 5/7B existing props:",
        "#   - 0 retail .mdl triangle intersections (0 wall/ceiling/beam/floor clips).",
        "#   - 0 .wok walkability blocks; slim wall panels & floor haze have colliders = [].",
        "#   - 154har and VIP suites 152har17/23/24/25 strictly excluded (0 entries).",
        "#   - Offsets are strictly ROOM-RELATIVE (world_pos - room_origin).",
        "# ==============================================================================",
        "",
    ]
    for p in PLACEMENTS:
        ox, oy, oz = mod_rooms[p.module][p.room]
        rx = p.world_xyz[0] - ox
        ry = p.world_xyz[1] - oy
        rz = p.world_xyz[2] - oz
        cols = COLLIDERS_BY_RESREF[p.resref]
        lines.append(
            f"# {p.module}/{p.room} -- {p.note} | World ({p.world_xyz[0]:.2f}, {p.world_xyz[1]:.2f}, {p.world_xyz[2]:.2f})"
        )
        lines.append("[[room_replacements]]")
        lines.append(f'resref = "{p.resref}"')
        lines.append(f'file = "models/{p.resref}.glb"')
        lines.append(f'modules = ["{p.module}"]')
        lines.append(f'room = "{p.room}"')
        lines.append("hide_nodes = []")
        lines.append(f"offset = [{rx:.3f}, {ry:.3f}, {rz:.3f}]")
        lines.append(f"yaw_deg = {p.yaw_deg:.1f}")
        if not cols:
            lines.append("colliders = []")
        else:
            lines.append("colliders = [")
            for c in cols:
                lines.append(
                    f"  [{c[0]:.2f}, {c[1]:.2f}, {c[2]:.2f}, {c[3]:.2f}, {c[4]:.2f}, {c[5]:.2f}, {c[6]:.2f}],"
                )
            lines.append("]")
        lines.append("")
    text = "\n".join(lines)
    assert text.isascii(), "TOML fragment must be pure 7-bit ASCII"
    out_path.parent.mkdir(parents=True, exist_ok=True)
    out_path.write_text(text, encoding="ascii")
    print(f"[TOML] Wrote {out_path} ({len(PLACEMENTS)} verified room_replacements entries)")


# ---------------------------------------------------------------------------
# Blender 4.5 Procedural 3951 BBY PBR Builder (8 Bespoke Hero GLBs)
# ---------------------------------------------------------------------------

def build_all_glbs(pack_dir: Path, only: set[str] | None = None) -> None:
    import bmesh
    import bpy
    from mathutils import Euler, Matrix, Vector

    models_dir = pack_dir / "models"
    models_dir.mkdir(parents=True, exist_ok=True)

    # --- Scene & Export Hygiene ---
    def reset_scene() -> None:
        bpy.ops.wm.read_factory_settings(use_empty=True)
        for col in (bpy.data.objects, bpy.data.meshes, bpy.data.materials, bpy.data.images, bpy.data.node_groups):
            for item in list(col):
                col.remove(item, do_unlink=True)

    def get_gltf_ao_group():
        name = "glTF Material Output"
        if name in bpy.data.node_groups:
            return bpy.data.node_groups[name]
        ng = bpy.data.node_groups.new(name, "ShaderNodeTree")
        ng.interface.new_socket(name="Occlusion", in_out="INPUT", socket_type="NodeSocketFloat")
        return ng

    def load_packed_png(name: str, arr: np.ndarray, tmp_dir: Path, non_color: bool = False):
        p = tmp_dir / f"{name}.png"
        if not p.is_file():
            save_png(p, arr)
        img = bpy.data.images.load(str(p), check_existing=False)
        img.name = name
        img.colorspace_settings.name = "Non-Color" if non_color else "sRGB"
        img.pack()
        return img

    def make_mat(
        name: str,
        tmp_dir: Path,
        albedo: np.ndarray,
        normal: np.ndarray | None = None,
        orm: np.ndarray | None = None,
        emissive: np.ndarray | None = None,
        alpha_mode: str = "OPAQUE",
        double_sided: bool = False,
    ):
        if name in bpy.data.materials:
            bpy.data.materials.remove(bpy.data.materials[name])
        mat = bpy.data.materials.new(name=name)
        mat.use_nodes = True
        mat.use_backface_culling = not double_sided
        nt = mat.node_tree
        nt.nodes.clear()
        out = nt.nodes.new("ShaderNodeOutputMaterial")
        bsdf = nt.nodes.new("ShaderNodeBsdfPrincipled")
        nt.links.new(bsdf.outputs["BSDF"], out.inputs["Surface"])

        tex_bc = nt.nodes.new("ShaderNodeTexImage")
        tex_bc.image = load_packed_png(f"{name}_bc", albedo, tmp_dir, non_color=False)
        nt.links.new(tex_bc.outputs["Color"], bsdf.inputs["Base Color"])

        if alpha_mode == "BLEND":
            nt.links.new(tex_bc.outputs["Alpha"], bsdf.inputs["Alpha"])
            if hasattr(mat, "blend_method"):
                mat.blend_method = "BLEND"

        mat["_pr_alpha_mode"] = alpha_mode
        mat["_pr_double_sided"] = bool(double_sided)

        if orm is not None:
            tex_orm = nt.nodes.new("ShaderNodeTexImage")
            tex_orm.image = load_packed_png(f"{name}_orm", orm, tmp_dir, non_color=True)
            sep = nt.nodes.new("ShaderNodeSeparateColor")
            nt.links.new(tex_orm.outputs["Color"], sep.inputs["Color"])
            nt.links.new(sep.outputs["Green"], bsdf.inputs["Roughness"])
            nt.links.new(sep.outputs["Blue"], bsdf.inputs["Metallic"])
            ao_grp = nt.nodes.new("ShaderNodeGroup")
            ao_grp.node_tree = get_gltf_ao_group()
            nt.links.new(sep.outputs["Red"], ao_grp.inputs["Occlusion"])

        if normal is not None:
            tex_nm = nt.nodes.new("ShaderNodeTexImage")
            tex_nm.image = load_packed_png(f"{name}_nm", normal, tmp_dir, non_color=True)
            nmap = nt.nodes.new("ShaderNodeNormalMap")
            nmap.inputs["Strength"].default_value = 1.0
            nt.links.new(tex_nm.outputs["Color"], nmap.inputs["Color"])
            nt.links.new(nmap.outputs["Normal"], bsdf.inputs["Normal"])

        if emissive is not None:
            tex_em = nt.nodes.new("ShaderNodeTexImage")
            tex_em.image = load_packed_png(f"{name}_em", emissive, tmp_dir, non_color=False)
            nt.links.new(tex_em.outputs["Color"], bsdf.inputs["Emission Color"])
            # Strictly 1.0 so KHR_materials_emissive_strength > 1.0 is NEVER emitted!
            bsdf.inputs["Emission Strength"].default_value = 1.0
            # Record capped emissiveFactor (<= 0.70) for post-export GLB patcher
            max_c = np.max(emissive, axis=(0, 1))
            mat["_pr_em_factor"] = [
                min(0.70, float(max_c[0])),
                min(0.70, float(max_c[1])),
                min(0.70, float(max_c[2])),
            ]
        return mat

    # --- Guaranteed Non-Inverted UV Projection (0.0% inverted UVs in glTF!) ---
    def assign_box_uvs(bm, scale: float = 0.75) -> None:
        uv_layer = bm.loops.layers.uv.verify()
        for f in bm.faces:
            n = f.normal
            ax, ay, az = abs(n.x), abs(n.y), abs(n.z)
            # Pick orthonormal (u_axis, v_axis) forming a right-handed basis with face normal
            if az >= ax and az >= ay:
                u_ax = Vector((1.0, 0.0, 0.0)) if n.z >= 0 else Vector((-1.0, 0.0, 0.0))
                v_ax = Vector((0.0, 1.0, 0.0))
            elif ax >= ay:
                u_ax = Vector((0.0, 1.0, 0.0)) if n.x >= 0 else Vector((0.0, -1.0, 0.0))
                v_ax = Vector((0.0, 0.0, 1.0))
            else:
                u_ax = Vector((-1.0, 0.0, 0.0)) if n.y >= 0 else Vector((1.0, 0.0, 0.0))
                v_ax = Vector((0.0, 0.0, 1.0))
            pts = []
            for lp in f.loops:
                co = lp.vert.co
                u = float(co.dot(u_ax)) * scale + 0.5
                v = float(co.dot(v_ax)) * scale + 0.5
                pts.append([u, v])
            # Verify positive signed 2D area in Blender UV space -> negative in glTF V-down (0% inverted!)
            area2 = 0.0
            k = len(pts)
            for i in range(k):
                x0, y0 = pts[i]
                x1, y1 = pts[(i + 1) % k]
                area2 += x0 * y1 - x1 * y0
            if area2 < 0.0:
                for p in pts:
                    p[0] = 1.0 - p[0]
            for lp, p in zip(f.loops, pts):
                lp[uv_layer].uv = (p[0], p[1])

    def finalize_bm(bm, name: str, mat, smooth: bool = False, uv_scale: float = 0.75, auto_uv: bool = True):
        if len(bm.faces) == 0:
            bm.free()
            return None
        bmesh.ops.triangulate(bm, faces=list(bm.faces))
        bmesh.ops.recalc_face_normals(bm, faces=list(bm.faces))
        # Strip any near-zero-area degenerate tris
        bad = [f for f in bm.faces if f.calc_area() < 1e-8]
        if bad:
            bmesh.ops.delete(bm, geom=bad, context="FACES")
        if auto_uv:
            assign_box_uvs(bm, scale=uv_scale)
        else:
            # Verify every manually-UVed face has positive Blender UV area (0% inverted!)
            uv_layer = bm.loops.layers.uv.verify()
            for f in bm.faces:
                pts = [lp[uv_layer].uv for lp in f.loops]
                if len(pts) >= 3:
                    a2 = (pts[1][0] - pts[0][0]) * (pts[2][1] - pts[0][1]) - (pts[1][1] - pts[0][1]) * (pts[2][0] - pts[0][0])
                    if a2 < 0.0:
                        for lp in f.loops:
                            lp[uv_layer].uv = (1.0 - lp[uv_layer].uv[0], lp[uv_layer].uv[1])
        mesh = bpy.data.meshes.new(name)
        bm.to_mesh(mesh)
        bm.free()
        for poly in mesh.polygons:
            poly.use_smooth = smooth
        obj = bpy.data.objects.new(name, mesh)
        bpy.context.collection.objects.link(obj)
        obj.data.materials.append(mat)
        return obj

    # --- Closed Solid BMesh Primitives (0 Red Backfaces Guaranteed!) ---
    def xform_mat(pos, rot_xyz=(0.0, 0.0, 0.0)):
        return Matrix.Translation(Vector(pos)) @ Euler(rot_xyz, "XYZ").to_matrix().to_4x4()

    def add_box(bm, center, size, bevel: float = 0.0, rot_xyz=(0.0, 0.0, 0.0)):
        sub = bmesh.new()
        sx, sy, sz = size
        bmesh.ops.create_cube(sub, size=1.0, matrix=Matrix.Diagonal((sx, sy, sz, 1.0)))
        if bevel > 0.0:
            b = min(bevel, min(sx, sy, sz) * 0.28)
            bmesh.ops.bevel(sub, geom=list(sub.edges), offset=b, segments=1, affect="EDGES", clamp_overlap=True)
        bmesh.ops.recalc_face_normals(sub, faces=list(sub.faces))
        bmesh.ops.transform(sub, matrix=xform_mat(center, rot_xyz), verts=list(sub.verts))
        me = bpy.data.meshes.new("_tmp")
        sub.to_mesh(me)
        sub.free()
        bm.from_mesh(me)
        bpy.data.meshes.remove(me)

    def add_cyl(bm, center, r1: float, r2: float, depth: float, segs: int = 16, rot_xyz=(0.0, 0.0, 0.0)):
        sub = bmesh.new()
        bmesh.ops.create_cone(
            sub,
            cap_ends=True,
            cap_tris=False,
            segments=segs,
            radius1=r1,
            radius2=r2,
            depth=depth,
            matrix=xform_mat(center, rot_xyz),
        )
        bmesh.ops.recalc_face_normals(sub, faces=list(sub.faces))
        me = bpy.data.meshes.new("_tmp")
        sub.to_mesh(me)
        sub.free()
        bm.from_mesh(me)
        bpy.data.meshes.remove(me)

    def add_sphere(bm, center, radii, segs: int = 16, rings: int = 10, rot_xyz=(0.0, 0.0, 0.0)):
        sub = bmesh.new()
        bmesh.ops.create_uvsphere(sub, u_segments=segs, v_segments=rings, radius=1.0)
        bmesh.ops.transform(
            sub,
            matrix=xform_mat(center, rot_xyz) @ Matrix.Diagonal((radii[0], radii[1], radii[2], 1.0)),
            verts=list(sub.verts),
        )
        bmesh.ops.recalc_face_normals(sub, faces=list(sub.faces))
        me = bpy.data.meshes.new("_tmp")
        sub.to_mesh(me)
        sub.free()
        bm.from_mesh(me)
        bpy.data.meshes.remove(me)

    def add_tube_path(bm, pts: list[tuple[float, float, float]], radius: float, segs: int = 10):
        """Builds a solid closed capped tubular cable/pipe along 3D polyline pts."""
        if len(pts) < 2:
            return
        sub = bmesh.new()
        rings = []
        vecs = [Vector(p) for p in pts]
        prev_u = None
        for i, p in enumerate(vecs):
            if i == 0:
                t = (vecs[1] - vecs[0]).normalized()
            elif i == len(vecs) - 1:
                t = (vecs[-1] - vecs[-2]).normalized()
            else:
                t = ((vecs[i + 1] - vecs[i]).normalized() + (vecs[i] - vecs[i - 1]).normalized())
                t = t.normalized() if t.length > 1e-6 else (vecs[i + 1] - vecs[i]).normalized()
            if prev_u is None:
                ref = Vector((0.0, 0.0, 1.0)) if abs(t.z) < 0.85 else Vector((1.0, 0.0, 0.0))
                u = t.cross(ref).normalized()
            else:
                u = (prev_u - t * prev_u.dot(t))
                u = u.normalized() if u.length > 1e-6 else t.cross(Vector((0.0, 0.0, 1.0))).normalized()
            v = t.cross(u).normalized()
            prev_u = u
            ring = []
            for k in range(segs):
                ang = 2.0 * math.pi * k / segs
                co = p + (u * math.cos(ang) + v * math.sin(ang)) * radius
                ring.append(sub.verts.new(co))
            rings.append(ring)
        for i in range(len(rings) - 1):
            r0, r1 = rings[i], rings[i + 1]
            for k in range(segs):
                kn = (k + 1) % segs
                sub.faces.new((r0[k], r0[kn], r1[kn], r1[k]))
        sub.faces.new(list(reversed(rings[0])))
        sub.faces.new(list(rings[-1]))
        bmesh.ops.recalc_face_normals(sub, faces=list(sub.faces))
        me = bpy.data.meshes.new("_tmp")
        sub.to_mesh(me)
        sub.free()
        bm.from_mesh(me)
        bpy.data.meshes.remove(me)

    def add_handwheel(bm, center, radius: float, tube_r: float, rot_xyz=(0.0, 0.0, 0.0)):
        """Builds a solid closed circular valve handwheel with 4 spokes + central hub."""
        m = xform_mat(center, rot_xyz)
        segs = 14
        rim_pts = []
        for k in range(segs + 1):
            a = 2.0 * math.pi * k / segs
            p = m @ Vector((radius * math.cos(a), radius * math.sin(a), 0.0))
            rim_pts.append((p.x, p.y, p.z))
        # Build closed torus via paired rings
        sub = bmesh.new()
        rings = []
        t_segs = 8
        for k in range(segs):
            a = 2.0 * math.pi * k / segs
            ca, sa = math.cos(a), math.sin(a)
            ring = []
            for j in range(t_segs):
                b = 2.0 * math.pi * j / t_segs
                rr = radius + tube_r * math.cos(b)
                zz = tube_r * math.sin(b)
                p = m @ Vector((rr * ca, rr * sa, zz))
                ring.append(sub.verts.new(p))
            rings.append(ring)
        for k in range(segs):
            r0, r1 = rings[k], rings[(k + 1) % segs]
            for j in range(t_segs):
                jn = (j + 1) % t_segs
                sub.faces.new((r0[j], r1[j], r1[jn], r0[jn]))
        bmesh.ops.recalc_face_normals(sub, faces=list(sub.faces))
        me = bpy.data.meshes.new("_tmp")
        sub.to_mesh(me)
        sub.free()
        bm.from_mesh(me)
        bpy.data.meshes.remove(me)
        # Central hub + 4 spokes
        add_cyl(bm, center, tube_r * 2.1, tube_r * 2.1, tube_r * 2.4, segs=10, rot_xyz=rot_xyz)
        for sp in range(2):
            sp_m = m @ Euler((0.0, 0.0, sp * math.pi * 0.5), "XYZ").to_matrix().to_4x4()
            sp_e = sp_m.to_euler("XYZ")
            add_box(bm, center, (radius * 1.92, tube_r * 1.3, tube_r * 1.3), bevel=0.002, rot_xyz=(sp_e.x, sp_e.y, sp_e.z))

    def add_mapped_quad_slab(bm, center, w: float, h: float, thick: float, rot_xyz=(0.0, 0.0, 0.0)):
        """Solid thin display/placard slab whose front (-Y) face maps full UV [0..1]x[0..1] right-side-up."""
        sub = bmesh.new()
        uv_l = sub.loops.layers.uv.verify()
        hw, hh, ht = w * 0.5, h * 0.5, thick * 0.5
        # 8 verts: front face at y = -ht, back face at y = +ht
        v = [
            sub.verts.new((-hw, -ht, -hh)),  # 0 front BL
            sub.verts.new((+hw, -ht, -hh)),  # 1 front BR
            sub.verts.new((+hw, -ht, +hh)),  # 2 front TR
            sub.verts.new((-hw, -ht, +hh)),  # 3 front TL
            sub.verts.new((-hw, +ht, -hh)),  # 4 back BL
            sub.verts.new((+hw, +ht, -hh)),  # 5 back BR
            sub.verts.new((+hw, +ht, +hh)),  # 6 back TR
            sub.verts.new((-hw, +ht, +hh)),  # 7 back TL
        ]
        # Outward CCW faces
        f_front = sub.faces.new((v[0], v[1], v[2], v[3]))
        f_back = sub.faces.new((v[5], v[4], v[7], v[6]))
        f_left = sub.faces.new((v[4], v[0], v[3], v[7]))
        f_right = sub.faces.new((v[1], v[5], v[6], v[2]))
        f_top = sub.faces.new((v[3], v[2], v[6], v[7]))
        f_bot = sub.faces.new((v[4], v[5], v[1], v[0]))
        # Front face maps [0..1]x[0..1] upright (positive Blender UV area -> 0% inverted!)
        for lp, uv in zip(f_front.loops, ((0.0, 0.0), (1.0, 0.0), (1.0, 1.0), (0.0, 1.0))):
            lp[uv_l].uv = uv
        for f in (f_back, f_left, f_right, f_top, f_bot):
            for lp, uv in zip(f.loops, ((0.02, 0.02), (0.08, 0.02), (0.08, 0.08), (0.02, 0.08))):
                lp[uv_l].uv = uv
        bmesh.ops.transform(sub, matrix=xform_mat(center, rot_xyz), verts=list(sub.verts))
        me = bpy.data.meshes.new("_tmp")
        sub.to_mesh(me)
        sub.free()
        bm.from_mesh(me)
        bpy.data.meshes.remove(me)

    def add_vapor_card(bm, center, w: float, h: float, rot_xyz=(0.0, 0.0, 0.0)):
        """Single double-sided translucent BLEND vapor/haze card with full [0..1]x[0..1] UVs."""
        sub = bmesh.new()
        uv_l = sub.loops.layers.uv.verify()
        hw, hh = w * 0.5, h * 0.5
        v0 = sub.verts.new((-hw, 0.0, -hh))
        v1 = sub.verts.new((+hw, 0.0, -hh))
        v2 = sub.verts.new((+hw, 0.0, +hh))
        v3 = sub.verts.new((-hw, 0.0, +hh))
        f = sub.faces.new((v0, v1, v2, v3))
        for lp, uv in zip(f.loops, ((0.0, 0.0), (1.0, 0.0), (1.0, 1.0), (0.0, 1.0))):
            lp[uv_l].uv = uv
        bmesh.ops.transform(sub, matrix=xform_mat(center, rot_xyz), verts=list(sub.verts))
        me = bpy.data.meshes.new("_tmp")
        sub.to_mesh(me)
        sub.free()
        bm.from_mesh(me)
        bpy.data.meshes.remove(me)

    def patch_glb(glb_path: Path, mat_flags: dict[str, dict[str, Any]]) -> None:
        raw = glb_path.read_bytes()
        magic, ver, _tot = struct.unpack_from("<III", raw, 0)
        assert magic == 0x46546C67 and ver == 2
        jlen, jtype = struct.unpack_from("<II", raw, 12)
        assert jtype == 0x4E4F534A
        gltf = json.loads(raw[20 : 20 + jlen].decode("utf-8"))
        bin_chunk = raw[20 + jlen :]

        gltf.setdefault("asset", {}).setdefault("extras", {})["odyssey_z_up"] = True

        for m in gltf.get("materials", []):
            mname = m.get("name", "")
            fl = mat_flags.get(mname, {})
            if "extras" in m:
                for k in list(m["extras"].keys()):
                    if k.startswith("_pr_"):
                        del m["extras"][k]
                if not m["extras"]:
                    del m["extras"]
            am = fl.get("alpha_mode", "OPAQUE")
            if am == "BLEND":
                m["alphaMode"] = "BLEND"
            else:
                m.pop("alphaMode", None)
                m.pop("alphaCutoff", None)
            if fl.get("double_sided", False):
                m["doubleSided"] = True
            else:
                m.pop("doubleSided", None)
            if "em_factor" in fl:
                ef = [min(0.70, max(0.0, float(c))) for c in fl["em_factor"]]
                m["emissiveFactor"] = ef
            elif "emissiveFactor" in m:
                m["emissiveFactor"] = [min(0.70, float(c)) for c in m["emissiveFactor"]]
            if "extensions" in m and "KHR_materials_emissive_strength" in m["extensions"]:
                del m["extensions"]["KHR_materials_emissive_strength"]
                if not m["extensions"]:
                    del m["extensions"]

        if "extensionsUsed" in gltf:
            gltf["extensionsUsed"] = [e for e in gltf["extensionsUsed"] if e != "KHR_materials_emissive_strength"]
            if not gltf["extensionsUsed"]:
                del gltf["extensionsUsed"]

        jbytes = json.dumps(gltf, separators=(",", ":")).encode("utf-8")
        pad = (4 - (len(jbytes) % 4)) % 4
        jbytes += b" " * pad
        total_len = 12 + 8 + len(jbytes) + len(bin_chunk)
        out = struct.pack("<III", 0x46546C67, 2, total_len) + struct.pack("<II", len(jbytes), 0x4E4F534A) + jbytes + bin_chunk
        glb_path.write_bytes(out)

    def export_asset(stem: str, objs: list[Any], mat_flags: dict[str, dict[str, Any]]) -> None:
        out_path = models_dir / f"{stem}.glb"
        bpy.ops.object.select_all(action="DESELECT")
        for o in objs:
            if o is not None:
                o.select_set(True)
        bpy.ops.export_scene.gltf(
            filepath=str(out_path),
            export_format="GLB",
            use_selection=True,
            export_yup=False,
            export_apply=True,
            export_texcoords=True,
            export_normals=True,
            export_materials="EXPORT",
            export_image_format="AUTO",
            export_extras=True,
        )
        patch_glb(out_path, mat_flags)
        mn, mx = _read_glb_aabb(out_path)
        sz = mx - mn
        print(
            f"[GLB] {out_path.name}: {out_path.stat().st_size / 1024:.1f} KB | "
            f"size=({sz[0]:.2f}x{sz[1]:.2f}x{sz[2]:.2f}m) min_z={mn[2]:.3f} max_z={mx[2]:.3f}"
        )

    # -----------------------------------------------------------------------
    # Pre-compute 100% POT (512x512 / 256x256) Procedural 3951 BBY PBR Textures
    # Every primary material has genuine varied MR (g_span >= 28) & NM (r/g_span >= 30) + AO!
    # -----------------------------------------------------------------------
    S = 512
    yy, xx = np.mgrid[0:S, 0:S].astype(np.float32) / S
    n_f = fbm(S, S, 101, 5)
    n_g = fbm(S, S, 203, 4)
    br_h = brushed_noise(S, S, 307, horiz=True)
    br_v = brushed_noise(S, S, 409, horiz=False)

    seam_x = ((np.abs((xx * 2.0) % 1.0 - 0.5) > 0.488) | (np.abs(xx - 0.5) < 0.005)).astype(np.float32)
    seam_y = ((np.abs((yy * 2.0) % 1.0 - 0.5) > 0.488) | (np.abs(yy - 0.25) < 0.004) | (np.abs(yy - 0.75) < 0.004)).astype(np.float32)
    seams = np.maximum(seam_x, seam_y)
    edge_w = np.clip(
        (np.abs((xx * 2.0) % 1.0 - 0.5) > 0.468).astype(np.float32)
        + (np.abs((yy * 2.0) % 1.0 - 0.5) > 0.468).astype(np.float32),
        0.0,
        1.0,
    ) * (1.0 - seams) * np.clip((n_f - 0.40) * 3.0, 0.0, 1.0)
    lx, ly = (xx * 2.0) % 1.0, (yy * 2.0) % 1.0
    rivets = np.zeros((S, S), dtype=np.float32)
    for rx in (0.048, 0.50, 0.952):
        for ry in (0.048, 0.952):
            d = np.sqrt((lx - rx) ** 2 + (ly - ry) ** 2)
            rivets = np.maximum(rivets, np.clip(1.0 - d / 0.016, 0.0, 1.0))
    oil = np.clip((n_g - 0.44) * 2.6, 0.0, 1.0) * (0.35 + 0.65 * br_v)
    soot = np.clip((n_g - 0.52) * 3.0, 0.0, 1.0)

    def make_specs() -> dict[str, dict[str, Any]]:
        sp: dict[str, dict[str, Any]] = {}

        # 1. Weathered Republic Naval Slate-Steel (Harbinger Hull & Bulkhead Armor)
        h_nv = np.clip(0.55 + 0.14 * br_h + 0.08 * n_f - 0.46 * seams + 0.24 * rivets, 0.0, 1.0)
        nv_rgb = np.stack([
            0.26 + 0.10 * br_h + 0.12 * edge_w - 0.12 * seams - 0.09 * oil,
            0.30 + 0.10 * br_h + 0.12 * edge_w - 0.12 * seams - 0.09 * oil,
            0.35 + 0.11 * br_h + 0.13 * edge_w - 0.12 * seams - 0.08 * oil,
        ], axis=-1)
        nv_orm = np.stack([
            np.clip(0.95 - 0.46 * seams - 0.18 * oil, 0.30, 1.0),
            np.clip(0.32 + 0.26 * (1.0 - br_h) + 0.22 * seams + 0.18 * oil - 0.10 * edge_w, 0.16, 0.90),
            np.clip(0.84 - 0.30 * seams - 0.22 * oil + 0.10 * edge_w, 0.28, 0.96),
        ], axis=-1)
        sp["naval_steel"] = dict(albedo=np.clip(nv_rgb, 0, 1), normal=height_to_normal(h_nv, 3.2), orm=nv_orm)

        # 2. Scorched Dark Gunmetal / Cast Iron Engine Chassis
        h_gm = np.clip(0.52 + 0.16 * n_f + 0.14 * br_v - 0.36 * seams + 0.20 * rivets, 0.0, 1.0)
        gm_rgb = np.stack([
            0.13 + 0.07 * br_h + 0.08 * edge_w - 0.06 * soot,
            0.14 + 0.07 * br_h + 0.08 * edge_w - 0.06 * soot,
            0.16 + 0.08 * br_h + 0.09 * edge_w - 0.06 * soot,
        ], axis=-1)
        gm_orm = np.stack([
            np.clip(0.92 - 0.36 * seams - 0.24 * soot, 0.28, 1.0),
            np.clip(0.36 + 0.28 * (1.0 - br_h) + 0.22 * soot, 0.20, 0.92),
            np.clip(0.80 - 0.32 * soot - 0.16 * seams, 0.24, 0.94),
        ], axis=-1)
        sp["dark_gunmetal"] = dict(albedo=np.clip(gm_rgb, 0, 1), normal=height_to_normal(h_gm, 3.4), orm=gm_orm)

        # 3. Republic Fleet Crimson-Ochre Chipped Trim & Valve Enamel
        chip = np.clip((n_f - 0.56) * 4.5, 0.0, 1.0) * (0.4 + 0.6 * edge_w)
        h_cr = np.clip(0.58 + 0.10 * br_h - 0.28 * chip - 0.36 * seams + 0.20 * rivets, 0.0, 1.0)
        cr_rgb = np.stack([
            0.44 * (1.0 - chip) + 0.34 * chip - 0.10 * oil,
            0.14 * (1.0 - chip) + 0.36 * chip - 0.06 * oil,
            0.11 * (1.0 - chip) + 0.39 * chip - 0.05 * oil,
        ], axis=-1)
        cr_orm = np.stack([
            np.clip(0.94 - 0.38 * seams - 0.16 * oil, 0.34, 1.0),
            np.clip(0.46 + 0.22 * (1.0 - n_f) + 0.18 * oil - 0.22 * chip, 0.18, 0.88),
            np.clip(0.22 + 0.66 * chip, 0.14, 0.92),
        ], axis=-1)
        sp["republic_crimson"] = dict(albedo=np.clip(cr_rgb, 0, 1), normal=height_to_normal(h_cr, 3.0), orm=cr_orm)

        # 4. Insulated Olive-Slate Coolant Pipe Jacket + Frost/Condensation Streaks
        rib_y = 0.5 + 0.5 * np.sin(yy * 2.0 * math.pi * 14.0)
        frost = np.clip((n_g - 0.55) * 3.0, 0.0, 1.0) * np.clip(1.2 - yy * 0.7, 0.2, 1.0)
        h_cl = np.clip(0.50 + 0.16 * rib_y + 0.12 * n_f - 0.24 * seams, 0.0, 1.0)
        cl_rgb = np.stack([
            0.22 + 0.08 * br_v + 0.22 * frost - 0.07 * oil,
            0.27 + 0.09 * br_v + 0.26 * frost - 0.07 * oil,
            0.26 + 0.09 * br_v + 0.29 * frost - 0.06 * oil,
        ], axis=-1)
        cl_orm = np.stack([
            np.clip(0.92 - 0.26 * seams - 0.18 * oil, 0.34, 1.0),
            np.clip(0.54 + 0.24 * (1.0 - rib_y) - 0.22 * frost + 0.14 * oil, 0.22, 0.92),
            np.clip(0.46 - 0.32 * frost - 0.16 * oil, 0.08, 0.72),
        ], axis=-1)
        sp["coolant_jacket"] = dict(albedo=np.clip(cl_rgb, 0, 1), normal=height_to_normal(h_cl, 3.2), orm=cl_orm)

        # 5. Burnished Brass / Exposed Copper Busbars & Valve Fittings
        h_cu = np.clip(0.54 + 0.14 * br_h + 0.10 * n_f - 0.20 * seams, 0.0, 1.0)
        ox_g = np.clip((n_g - 0.62) * 3.5, 0.0, 1.0)
        cu_rgb = np.stack([
            0.62 * (1.0 - ox_g) + 0.24 * ox_g - 0.08 * oil,
            0.40 * (1.0 - ox_g) + 0.38 * ox_g - 0.08 * oil,
            0.20 * (1.0 - ox_g) + 0.32 * ox_g - 0.05 * oil,
        ], axis=-1)
        cu_orm = np.stack([
            np.clip(0.94 - 0.24 * ox_g - 0.18 * oil, 0.36, 1.0),
            np.clip(0.28 + 0.28 * ox_g + 0.20 * (1.0 - br_h), 0.16, 0.88),
            np.clip(0.92 - 0.52 * ox_g, 0.28, 0.98),
        ], axis=-1)
        sp["copper_brass"] = dict(albedo=np.clip(cu_rgb, 0, 1), normal=height_to_normal(h_cu, 2.8), orm=cu_orm)

        # 6. Braided Armored Cabling / Scorched Rubber Insulation
        braid = 0.5 + 0.5 * np.sin((xx + yy) * 2.0 * math.pi * 24.0) * np.sin((xx - yy) * 2.0 * math.pi * 24.0)
        h_cb = np.clip(0.50 + 0.26 * braid + 0.10 * n_f, 0.0, 1.0)
        cb_rgb = np.stack([
            0.12 + 0.08 * braid + 0.05 * n_f - 0.04 * soot,
            0.125 + 0.08 * braid + 0.05 * n_f - 0.04 * soot,
            0.135 + 0.08 * braid + 0.05 * n_f - 0.04 * soot,
        ], axis=-1)
        cb_orm = np.stack([
            np.clip(0.88 - 0.24 * (1.0 - braid), 0.40, 1.0),
            np.clip(0.56 + 0.28 * (1.0 - braid) + 0.12 * soot, 0.36, 0.94),
            np.clip(0.18 + 0.24 * braid, 0.06, 0.48),
        ], axis=-1)
        sp["armored_cable"] = dict(albedo=np.clip(cb_rgb, 0, 1), normal=height_to_normal(h_cb, 3.6), orm=cb_orm)

        # 7. Republic Trooper Ochre-Bronze Armor & Helmet Shell (3951 BBY KotOR Republic Soldier Palette!)
        scuff = np.clip((n_f - 0.58) * 4.0, 0.0, 1.0)
        h_tr = np.clip(0.56 + 0.10 * br_h - 0.26 * scuff - 0.22 * seams + 0.16 * rivets, 0.0, 1.0)
        tr_rgb = np.stack([
            0.56 * (1.0 - scuff) + 0.38 * scuff - 0.08 * oil,
            0.34 * (1.0 - scuff) + 0.38 * scuff - 0.07 * oil,
            0.14 * (1.0 - scuff) + 0.40 * scuff - 0.04 * oil,
        ], axis=-1)
        tr_orm = np.stack([
            np.clip(0.95 - 0.30 * seams - 0.14 * oil, 0.40, 1.0),
            np.clip(0.38 + 0.26 * (1.0 - br_h) - 0.18 * scuff + 0.16 * oil, 0.16, 0.86),
            np.clip(0.56 + 0.36 * scuff - 0.14 * oil, 0.32, 0.94),
        ], axis=-1)
        sp["trooper_ochre"] = dict(albedo=np.clip(tr_rgb, 0, 1), normal=height_to_normal(h_tr, 3.0), orm=tr_orm)

        # 8. Heavy Olive-Drab Woven Tactical Canvas & Webbing Straps
        weave = 0.5 + 0.25 * np.sin(xx * 2.0 * math.pi * 48.0) + 0.25 * np.sin(yy * 2.0 * math.pi * 48.0)
        h_cv = np.clip(0.50 + 0.22 * weave + 0.14 * n_f, 0.0, 1.0)
        cv_rgb = np.stack([
            0.22 + 0.07 * weave + 0.06 * n_f - 0.05 * oil,
            0.25 + 0.08 * weave + 0.06 * n_f - 0.05 * oil,
            0.18 + 0.06 * weave + 0.05 * n_f - 0.04 * oil,
        ], axis=-1)
        cv_orm = np.stack([
            np.clip(0.92 - 0.22 * (1.0 - weave) - 0.14 * oil, 0.42, 1.0),
            np.clip(0.76 + 0.18 * (1.0 - weave) - 0.10 * oil, 0.62, 0.98),
            np.clip(0.04 + 0.06 * n_f, 0.02, 0.14),
        ], axis=-1)
        sp["tactical_canvas"] = dict(albedo=np.clip(cv_rgb, 0, 1), normal=height_to_normal(h_cv, 3.4), orm=cv_orm)

        # 9. Dark Charcoal Naval Chair Leather & Trooper Helmet Visor Cushion
        grain = fbm(S, S, 521, 5)
        h_lt = np.clip(0.52 + 0.24 * grain + 0.08 * n_f, 0.0, 1.0)
        lt_rgb = np.stack([
            0.11 + 0.06 * grain + 0.04 * n_f,
            0.12 + 0.06 * grain + 0.04 * n_f,
            0.14 + 0.07 * grain + 0.04 * n_f,
        ], axis=-1)
        lt_orm = np.stack([
            np.clip(0.90 - 0.18 * (1.0 - grain), 0.45, 1.0),
            np.clip(0.42 + 0.30 * grain, 0.24, 0.86),
            np.clip(0.06 + 0.08 * (1.0 - grain), 0.02, 0.18),
        ], axis=-1)
        sp["naval_leather"] = dict(albedo=np.clip(lt_rgb, 0, 1), normal=height_to_normal(h_lt, 3.0), orm=lt_orm)

        # 10. Off-White Weathered Republic Ceramic Mug + Coffee Stain
        h_mg = np.clip(0.54 + 0.14 * n_f + 0.08 * br_h, 0.0, 1.0)
        mg_rgb = np.stack([
            0.66 - 0.12 * oil + 0.06 * n_f,
            0.64 - 0.14 * oil + 0.06 * n_f,
            0.59 - 0.16 * oil + 0.05 * n_f,
        ], axis=-1)
        mg_orm = np.stack([
            np.clip(0.94 - 0.14 * oil, 0.55, 1.0),
            np.clip(0.24 + 0.32 * oil + 0.12 * n_f, 0.14, 0.78),
            np.clip(0.04 + 0.05 * n_f, 0.02, 0.12),
        ], axis=-1)
        sp["ceramic_mug"] = dict(albedo=np.clip(mg_rgb, 0, 1), normal=height_to_normal(h_mg, 2.2), orm=mg_orm)

        # 11. Slotted Industrial Deck Vent Grate Steel (HarGhost_DeckGrate)
        slats = (np.abs((yy * 10.0) % 1.0 - 0.5) < 0.32).astype(np.float32)
        h_gr = np.clip(0.32 + 0.42 * slats + 0.10 * br_h - 0.18 * seams, 0.0, 1.0)
        gr_rgb = np.stack([
            0.14 + 0.10 * slats + 0.06 * br_h - 0.05 * oil,
            0.16 + 0.10 * slats + 0.06 * br_h - 0.05 * oil,
            0.18 + 0.11 * slats + 0.06 * br_h - 0.05 * oil,
        ], axis=-1)
        gr_orm = np.stack([
            np.clip(0.45 + 0.48 * slats - 0.14 * oil, 0.25, 1.0),
            np.clip(0.34 + 0.32 * (1.0 - slats) + 0.16 * oil, 0.20, 0.90),
            np.clip(0.78 * slats + 0.24 * (1.0 - slats), 0.18, 0.92),
        ], axis=-1)
        sp["deck_grate"] = dict(albedo=np.clip(gr_rgb, 0, 1), normal=height_to_normal(h_gr, 3.6), orm=gr_orm)

        # 12. Dying Auxiliary Cyan Ion/Standby Strip Lamp (emissive <= 0.68, FULL PBR + grille relief!)
        grille = (np.abs((xx * 8.0) % 1.0 - 0.5) > 0.42).astype(np.float32)
        scan = 0.72 + 0.28 * np.sin(yy * 2.0 * math.pi * 24.0)
        h_cy = np.clip(0.50 + 0.28 * grille + 0.08 * n_f, 0.0, 1.0)
        cy_glow = (1.0 - 0.75 * grille) * scan * (0.65 + 0.35 * n_g)
        cy_rgb = np.stack([0.08 + 0.10 * cy_glow, 0.22 + 0.36 * cy_glow, 0.28 + 0.40 * cy_glow], axis=-1)
        cy_em = np.stack([0.06 * cy_glow, 0.52 * cy_glow, 0.68 * cy_glow], axis=-1)
        cy_orm = np.stack([
            np.clip(0.92 - 0.25 * grille, 0.50, 1.0),
            np.clip(0.22 + 0.34 * grille + 0.12 * n_f, 0.14, 0.80),
            np.clip(0.12 + 0.62 * grille, 0.08, 0.84),
        ], axis=-1)
        sp["aux_cyan_lamp"] = dict(
            albedo=np.clip(cy_rgb, 0, 1),
            normal=height_to_normal(h_cy, 2.8),
            orm=cy_orm,
            emissive=np.clip(cy_em, 0, 0.68),
        )

        # 13. Dying Auxiliary Amber Emergency Strip / Caution Beacon (emissive <= 0.68, FULL PBR!)
        h_am = np.clip(0.50 + 0.26 * grille + 0.10 * n_f, 0.0, 1.0)
        am_glow = (1.0 - 0.72 * grille) * scan * (0.62 + 0.38 * n_g)
        am_rgb = np.stack([0.30 + 0.38 * am_glow, 0.18 + 0.24 * am_glow, 0.06 + 0.06 * am_glow], axis=-1)
        am_em = np.stack([0.68 * am_glow, 0.38 * am_glow, 0.10 * am_glow], axis=-1)
        sp["aux_amber_lamp"] = dict(
            albedo=np.clip(am_rgb, 0, 1),
            normal=height_to_normal(h_am, 2.8),
            orm=cy_orm,
            emissive=np.clip(am_em, 0, 0.68),
        )

        # 14. Pure Canon Aurebesh Flickering Duty Console Screen (HARBINGER / ALERT / AUX, <= 0.66)
        scr = np.zeros((S, S), dtype=np.float32)
        scr = np.maximum(scr, render_aurebesh_text(S, S, "HARBINGER", 0.08, 0.92, 0.74, 0.88, stroke=0.007))
        scr = np.maximum(scr, render_aurebesh_text(S, S, "ALERT", 0.10, 0.62, 0.46, 0.60, stroke=0.008))
        scr = np.maximum(scr, render_aurebesh_text(S, S, "AUX PWR", 0.10, 0.82, 0.18, 0.32, stroke=0.007))
        border = ((xx < 0.04) | (xx > 0.96) | (yy < 0.04) | (yy > 0.96) | ((np.abs(yy - 0.67) < 0.008) & (xx > 0.06) & (xx < 0.94))).astype(np.float32)
        # Subtle signal bar waveform on right-middle
        wave_y = 0.53 + 0.055 * np.sin(xx * 2.0 * math.pi * 6.0) * np.exp(-((xx - 0.78) ** 2) / 0.015)
        wave = ((np.abs(yy - wave_y) < 0.008) & (xx > 0.65) & (xx < 0.92)).astype(np.float32)
        scan_s = 0.78 + 0.22 * np.sin(yy * 2.0 * math.pi * 42.0)
        flicker_band = 1.0 - 0.35 * ((yy > 0.34) & (yy < 0.41)).astype(np.float32)
        amber_zone = (yy > 0.42) & (yy < 0.65)
        txt_cy = np.clip(scr * (~amber_zone) + border * 0.45 + wave, 0.0, 1.0) * scan_s * flicker_band
        txt_am = np.clip(scr * amber_zone, 0.0, 1.0) * scan_s
        sc_rgb = np.stack([
            0.03 + 0.08 * txt_cy + 0.54 * txt_am,
            0.05 + 0.40 * txt_cy + 0.30 * txt_am,
            0.07 + 0.50 * txt_cy + 0.06 * txt_am,
        ], axis=-1)
        sc_em = np.stack([
            0.06 * txt_cy + 0.66 * txt_am,
            0.48 * txt_cy + 0.34 * txt_am,
            0.64 * txt_cy + 0.08 * txt_am,
        ], axis=-1)
        h_sc = np.clip(0.50 + 0.16 * border + 0.10 * scan_s + 0.06 * n_f, 0.0, 1.0)
        sc_orm = np.stack([
            np.clip(0.95 - 0.20 * border, 0.60, 1.0),
            np.clip(0.18 + 0.28 * border + 0.14 * n_f, 0.12, 0.72),
            np.clip(0.10 + 0.48 * border, 0.06, 0.68),
        ], axis=-1)
        sp["ghost_screen"] = dict(
            albedo=np.clip(sc_rgb, 0, 1),
            normal=height_to_normal(h_sc, 2.2),
            orm=sc_orm,
            emissive=np.clip(sc_em, 0, 0.66),
        )

        # 15. Pure Canon Aurebesh Engineering Stencil / Gauge Placard (ION / COOLANT / RELAY, <= 0.64)
        pl = np.zeros((S, S), dtype=np.float32)
        pl = np.maximum(pl, render_aurebesh_text(S, S, "ION AUX", 0.08, 0.92, 0.72, 0.88, stroke=0.008))
        pl = np.maximum(pl, render_aurebesh_text(S, S, "COOLANT", 0.08, 0.92, 0.42, 0.58, stroke=0.007))
        pl = np.maximum(pl, render_aurebesh_text(S, S, "LOW FLOW", 0.08, 0.92, 0.14, 0.28, stroke=0.007))
        pl_b = ((xx < 0.04) | (xx > 0.96) | (yy < 0.04) | (yy > 0.96)).astype(np.float32)
        pl_rgb = np.stack([
            0.12 + 0.42 * pl + 0.20 * pl_b - 0.04 * oil,
            0.14 + 0.34 * pl + 0.18 * pl_b - 0.04 * oil,
            0.16 + 0.14 * pl + 0.16 * pl_b - 0.04 * oil,
        ], axis=-1)
        pl_em = np.stack([0.62 * pl, 0.40 * pl, 0.12 * pl], axis=-1)
        h_pl = np.clip(0.50 + 0.22 * pl_b + 0.14 * pl + 0.08 * n_f, 0.0, 1.0)
        sp["aurebesh_placard"] = dict(
            albedo=np.clip(pl_rgb, 0, 1),
            normal=height_to_normal(h_pl, 2.6),
            orm=sc_orm,
            emissive=np.clip(pl_em, 0, 0.64),
        )

        # 16. Pure Canon Aurebesh Datapad Manifest (LOG / CREW, <= 0.56)
        dp = np.zeros((S, S), dtype=np.float32)
        dp = np.maximum(dp, render_aurebesh_text(S, S, "CREW LOG", 0.10, 0.90, 0.68, 0.84, stroke=0.008))
        dp = np.maximum(dp, render_aurebesh_text(S, S, "DECK", 0.10, 0.72, 0.42, 0.56, stroke=0.008))
        dp = np.maximum(dp, render_aurebesh_text(S, S, "ALERT", 0.10, 0.78, 0.16, 0.30, stroke=0.008))
        dp_rgb = np.stack([0.04 + 0.14 * dp, 0.06 + 0.40 * dp, 0.08 + 0.48 * dp], axis=-1)
        dp_em = np.stack([0.10 * dp, 0.44 * dp, 0.56 * dp], axis=-1)
        sp["aurebesh_datapad"] = dict(
            albedo=np.clip(dp_rgb, 0, 1),
            normal=height_to_normal(h_sc, 2.2),
            orm=sc_orm,
            emissive=np.clip(dp_em, 0, 0.56),
        )

        # 17. Translucent BLEND Coolant Vapor / Low Deck Mist Card (soft zero-edge plume, alpha <= 0.34!)
        S2 = 256
        vy, vx = np.mgrid[0:S2, 0:S2].astype(np.float32) / S2
        vn1 = fbm(S2, S2, 701, 5)
        vn2 = fbm(S2, S2, 709, 4)
        # Soft elliptical radial mask guaranteed 0.0 at all 4 borders (ZERO hard quad seams!)
        rx_v = (vx - 0.5) * 2.0
        ry_v = (vy - 0.5) * 2.0
        rad = np.sqrt(rx_v * rx_v + ry_v * ry_v)
        edge_fade = np.clip(1.0 - rad, 0.0, 1.0) ** 1.85
        wisp = np.clip((vn1 * 0.65 + vn2 * 0.35 - 0.24) * 1.9, 0.0, 1.0)
        v_alpha = np.clip(edge_fade * wisp * 0.34, 0.0, 0.34)
        v_rgba = np.stack([
            0.44 + 0.14 * vn1,
            0.58 + 0.14 * vn1,
            0.64 + 0.14 * vn2,
            v_alpha,
        ], axis=-1)
        v_em = np.stack([0.05 * edge_fade * wisp, 0.12 * edge_fade * wisp, 0.16 * edge_fade * wisp], axis=-1)
        sp["coolant_vapor"] = dict(
            albedo=np.clip(v_rgba, 0, 1),
            emissive=np.clip(v_em, 0, 0.20),
            alpha_mode="BLEND",
            double_sided=True,
        )

        return sp

    specs = make_specs()

    def build_scene_mats(tmp_dir: Path, keys: dict[str, str]):
        mats = {}
        flags: dict[str, dict[str, Any]] = {}
        for short_k, mat_name in keys.items():
            s = specs[short_k]
            m = make_mat(mat_name, tmp_dir, **s)
            mats[short_k] = m
            flags[mat_name] = {
                "alpha_mode": m.get("_pr_alpha_mode", "OPAQUE"),
                "double_sided": bool(m.get("_pr_double_sided", False)),
            }
            if "_pr_em_factor" in m:
                flags[mat_name]["em_factor"] = list(m["_pr_em_factor"])
        return mats, flags

    with tempfile.TemporaryDirectory(prefix="pr_har_ghost_") as td:
        tmp_dir = Path(td)

        # ===================================================================
        # 1. pr_har153_ion_turbine.glb (~2.16 x 1.20 x 2.54 m)
        # ===================================================================
        if only is None or "pr_har153_ion_turbine" in only:
            reset_scene()
            mats, flags = build_scene_mats(tmp_dir, {
                "naval_steel": "Har153_Turbine_NavalSteel",
                "dark_gunmetal": "Har153_Turbine_Gunmetal",
                "republic_crimson": "Har153_Turbine_CrimsonTrim",
                "copper_brass": "Har153_Turbine_CopperCoil",
                "armored_cable": "Har153_Turbine_Conduit",
                "aux_cyan_lamp": "Har153_Turbine_IonCore_Glow",
                "aurebesh_placard": "Har153_Turbine_Placard",
            })
            bm_nv, bm_gm, bm_cr, bm_cu, bm_cb, bm_cy, bm_pl = [bmesh.new() for _ in range(7)]

            # Heavy cast-iron plinth & 8 deck anchor lugs
            add_box(bm_gm, (0.0, 0.0, 0.11), (2.12, 1.14, 0.22), bevel=0.025)
            add_box(bm_nv, (0.0, 0.0, 0.24), (1.98, 1.00, 0.06), bevel=0.012)
            for sx in (-0.98, -0.34, 0.34, 0.98):
                for sy in (-0.52, 0.52):
                    add_cyl(bm_gm, (sx, sy, 0.13), 0.045, 0.045, 0.10, segs=6)
            # Twin heavy yoke cradle frames supporting the horizontal turbine drum
            for sx in (-0.76, 0.76):
                add_box(bm_nv, (sx, 0.04, 0.98), (0.24, 0.98, 1.48), bevel=0.024)
                add_box(bm_gm, (sx, 0.04, 1.74), (0.30, 0.76, 0.12), bevel=0.015)
                # Diagonal armored gussets
                add_box(bm_gm, (sx, -0.36, 0.52), (0.14, 0.26, 0.48), bevel=0.012, rot_xyz=(0.35, 0.0, 0.0))
                add_box(bm_gm, (sx, 0.42, 0.52), (0.14, 0.26, 0.48), bevel=0.012, rot_xyz=(-0.35, 0.0, 0.0))
            # Horizontal ribbed Republic ion-turbine pressure drum (along X)
            add_cyl(bm_nv, (0.0, 0.04, 1.02), 0.46, 0.46, 1.46, segs=22, rot_xyz=(0.0, math.pi * 0.5, 0.0))
            for fx in (-0.58, -0.44, -0.30, -0.16, 0.0, 0.16, 0.30, 0.44, 0.58):
                add_cyl(bm_gm, (fx, 0.04, 1.02), 0.52, 0.52, 0.045, segs=22, rot_xyz=(0.0, math.pi * 0.5, 0.0))
            # Crimson Republic fleet livery collar bands + outer bolted end-caps
            for sx in (-0.66, 0.66):
                add_cyl(bm_cr, (sx, 0.04, 1.02), 0.49, 0.49, 0.11, segs=22, rot_xyz=(0.0, math.pi * 0.5, 0.0))
            for sx in (-0.92, 0.92):
                add_cyl(bm_gm, (sx, 0.04, 1.02), 0.38, 0.34, 0.16, segs=18, rot_xyz=(0.0, math.pi * 0.5, 0.0))
                add_cyl(bm_cu, (sx * 1.07, 0.04, 1.02), 0.18, 0.16, 0.08, segs=14, rot_xyz=(0.0, math.pi * 0.5, 0.0))
            # Front recessed armored plasma louver housing + eerie dying cyan ion glow core
            add_box(bm_gm, (0.0, -0.44, 1.02), (0.88, 0.24, 0.46), bevel=0.018)
            add_box(bm_cy, (0.0, -0.525, 1.02), (0.74, 0.08, 0.32), bevel=0.008)
            for lz in (0.90, 0.98, 1.06, 1.14):
                add_box(bm_nv, (0.0, -0.57, lz), (0.80, 0.032, 0.022), bevel=0.004, rot_xyz=(-0.24, 0.0, 0.0))
            # Upper twin armored reactor power conduits + copper induction rings rising to Z=2.52m
            for sx in (-0.42, 0.42):
                add_cyl(bm_nv, (sx, 0.08, 1.92), 0.145, 0.145, 0.94, segs=16)
                for cz in (1.68, 1.98, 2.28):
                    add_cyl(bm_cu, (sx, 0.08, cz), 0.175, 0.175, 0.055, segs=16)
                add_box(bm_gm, (sx, 0.24, 2.40), (0.34, 0.48, 0.24), bevel=0.02)
                # Braided thick power conduit dropping from rear manifold to deck plinth
                add_tube_path(
                    bm_cb,
                    [(sx, 0.42, 2.34), (sx * 1.15, 0.50, 1.85), (sx * 1.15, 0.50, 0.72), (sx * 0.95, 0.38, 0.24)],
                    0.058,
                    segs=10,
                )
            # Upper cross-brace beam & Canon Aurebesh engineering placard
            add_box(bm_cr, (0.0, 0.08, 2.14), (1.16, 0.18, 0.14), bevel=0.012)
            add_box(bm_gm, (0.76, -0.46, 1.24), (0.28, 0.06, 0.34), bevel=0.006)
            add_mapped_quad_slab(bm_pl, (0.76, -0.495, 1.24), 0.22, 0.26, 0.016)

            objs = [
                finalize_bm(bm_nv, "Turbine_NavalSteel", mats["naval_steel"], smooth=False),
                finalize_bm(bm_gm, "Turbine_Gunmetal", mats["dark_gunmetal"], smooth=False),
                finalize_bm(bm_cr, "Turbine_Crimson", mats["republic_crimson"], smooth=False),
                finalize_bm(bm_cu, "Turbine_Copper", mats["copper_brass"], smooth=True),
                finalize_bm(bm_cb, "Turbine_Cables", mats["armored_cable"], smooth=True),
                finalize_bm(bm_cy, "Turbine_IonGlow", mats["aux_cyan_lamp"], smooth=False),
                finalize_bm(bm_pl, "Turbine_Placard", mats["aurebesh_placard"], smooth=False, auto_uv=False),
            ]
            export_asset("pr_har153_ion_turbine", objs, flags)

        # ===================================================================
        # 2. pr_har153_coolant_manifold.glb (~1.76 x 0.70 x 2.38 m)
        # ===================================================================
        if only is None or "pr_har153_coolant_manifold" in only:
            reset_scene()
            mats, flags = build_scene_mats(tmp_dir, {
                "naval_steel": "Har153_Manifold_NavalSteel",
                "dark_gunmetal": "Har153_Manifold_Gunmetal",
                "coolant_jacket": "Har153_Manifold_CoolantPipe",
                "republic_crimson": "Har153_Manifold_ValveRed",
                "copper_brass": "Har153_Manifold_BrassGauge",
                "aurebesh_placard": "Har153_Manifold_GaugeScreen",
                "coolant_vapor": "Har153_Vapor_Mist",
            })
            bm_nv, bm_gm, bm_cl, bm_cr, bm_cu, bm_pl, bm_vp = [bmesh.new() for _ in range(7)]

            # Stepped condensation drip-pan base & rear structural mounting frame
            add_box(bm_gm, (0.0, 0.0, 0.07), (1.74, 0.68, 0.14), bevel=0.016)
            add_box(bm_nv, (0.0, 0.24, 1.22), (1.66, 0.16, 2.28), bevel=0.016)
            for hz in (0.48, 1.18, 1.88):
                add_box(bm_gm, (0.0, 0.14, hz), (1.72, 0.12, 0.09), bevel=0.01)
            # Triple vertical insulated coolant riser pipes + bolted flange rings
            for px, pr in ((-0.54, 0.125), (0.0, 0.155), (0.54, 0.125)):
                add_cyl(bm_cl, (px, -0.02, 1.24), pr, pr, 2.22, segs=18)
                for fz in (0.34, 0.92, 1.52, 2.08):
                    add_cyl(bm_gm, (px, -0.02, fz), pr + 0.036, pr + 0.036, 0.055, segs=18)
                # Top pipe manifold cap & vent nozzle
                add_cyl(bm_cu, (px, -0.02, 2.34), pr * 0.78, pr * 0.62, 0.08, segs=14)
            # Horizontal crossover pressure header + braided bypass loop
            add_cyl(bm_gm, (0.0, -0.02, 1.66), 0.085, 0.085, 1.32, segs=14, rot_xyz=(0.0, math.pi * 0.5, 0.0))
            add_tube_path(
                bm_cu,
                [(-0.54, -0.16, 0.78), (-0.36, -0.24, 0.78), (-0.18, -0.24, 0.96), (0.0, -0.18, 0.96)],
                0.032,
                segs=10,
            )
            # Twin weathered crimson manual shutoff handwheels
            for vx, vz in ((-0.54, 1.22), (0.54, 1.06)):
                add_cyl(bm_cu, (vx, -0.18, vz), 0.042, 0.042, 0.14, segs=10, rot_xyz=(math.pi * 0.5, 0.0, 0.0))
                add_handwheel(bm_cr, (vx, -0.26, vz), 0.145, 0.018, rot_xyz=(math.pi * 0.5, 0.0, 0.0))
            # Armored recessed analog pressure gauge cluster + Canon Aurebesh readout
            add_box(bm_gm, (0.0, -0.21, 1.36), (0.44, 0.12, 0.30), bevel=0.01)
            add_mapped_quad_slab(bm_pl, (0.0, -0.275, 1.36), 0.36, 0.22, 0.014)
            for gx in (-0.12, 0.0, 0.12):
                add_cyl(bm_cu, (gx, -0.22, 1.56), 0.048, 0.048, 0.05, segs=14, rot_xyz=(math.pi * 0.5, 0.0, 0.0))
            # Subtle crossed translucent BLEND coolant vapor plumes venting from upper left relief nozzle!
            add_vapor_card(bm_vp, (-0.38, -0.16, 1.98), 0.76, 0.72, rot_xyz=(0.0, 0.0, 0.18))
            add_vapor_card(bm_vp, (-0.34, -0.18, 2.02), 0.70, 0.68, rot_xyz=(0.0, 0.0, -0.58))
            add_vapor_card(bm_vp, (0.32, -0.16, 1.88), 0.58, 0.56, rot_xyz=(0.0, 0.0, 0.42))

            objs = [
                finalize_bm(bm_nv, "Manifold_NavalSteel", mats["naval_steel"], smooth=False),
                finalize_bm(bm_gm, "Manifold_Gunmetal", mats["dark_gunmetal"], smooth=False),
                finalize_bm(bm_cl, "Manifold_CoolantPipes", mats["coolant_jacket"], smooth=True),
                finalize_bm(bm_cr, "Manifold_Valves", mats["republic_crimson"], smooth=True),
                finalize_bm(bm_cu, "Manifold_Brass", mats["copper_brass"], smooth=True),
                finalize_bm(bm_pl, "Manifold_GaugePanel", mats["aurebesh_placard"], smooth=False, auto_uv=False),
                finalize_bm(bm_vp, "Manifold_VaporCards", mats["coolant_vapor"], smooth=False, auto_uv=False),
            ]
            export_asset("pr_har153_coolant_manifold", objs, flags)

        # ===================================================================
        # 3. pr_har153_relay_cabinet.glb (~1.24 x 0.56 x 2.00 m)
        # ===================================================================
        if only is None or "pr_har153_relay_cabinet" in only:
            reset_scene()
            mats, flags = build_scene_mats(tmp_dir, {
                "naval_steel": "Har153_Relay_NavalSteel",
                "dark_gunmetal": "Har153_Relay_ScorchedBay",
                "republic_crimson": "Har153_Relay_WarningTrim",
                "copper_brass": "Har153_Relay_BusbarCopper",
                "armored_cable": "Har153_Relay_FrayedCables",
                "aux_amber_lamp": "Har153_Relay_AmberLED",
                "aux_cyan_lamp": "Har153_Relay_CyanLED",
                "aurebesh_placard": "Har153_Relay_Placard",
            })
            bm_nv, bm_gm, bm_cr, bm_cu, bm_cb, bm_am, bm_cy, bm_pl = [bmesh.new() for _ in range(8)]

            # Solid cabinet walls forming recessed breaker interior (zero hollow backfaces!)
            add_box(bm_gm, (0.0, 0.06, 0.16), (1.06, 0.44, 0.32), bevel=0.015)  # base plinth
            add_box(bm_nv, (0.0, 0.22, 1.12), (1.04, 0.10, 1.66), bevel=0.012)  # back wall
            add_box(bm_nv, (-0.48, 0.06, 1.12), (0.09, 0.42, 1.66), bevel=0.01)  # left wall
            add_box(bm_nv, (0.48, 0.06, 1.12), (0.09, 0.42, 1.66), bevel=0.01)   # right wall
            add_box(bm_nv, (0.0, 0.06, 1.92), (1.08, 0.46, 0.14), bevel=0.016)   # top cap
            add_box(bm_cr, (0.0, -0.15, 1.80), (0.94, 0.05, 0.10), bevel=0.006)  # crimson header band
            # Internal shelves, copper busbars & scorched relay switches
            for sz in (0.62, 1.08, 1.50):
                add_box(bm_gm, (0.0, 0.08, sz), (0.86, 0.28, 0.045), bevel=0.005)
            for bx in (-0.28, 0.28):
                add_box(bm_cu, (bx, 0.14, 1.12), (0.045, 0.035, 1.24), bevel=0.004)
            # Relay breaker cartridges (some intact, middle-right blown/tilted)
            for rx, rz, tilt in ((-0.26, 1.32, 0.0), (0.0, 1.32, 0.0), (0.24, 1.28, 0.22), (-0.18, 0.86, 0.0)):
                add_box(bm_gm, (rx, 0.06, rz), (0.18, 0.18, 0.24), bevel=0.008, rot_xyz=(tilt, 0.0, tilt * 0.6))
                add_box(bm_cu, (rx, -0.04, rz + 0.04), (0.10, 0.04, 0.06), bevel=0.004)
            # Dying auxiliary status LED bars
            add_box(bm_am, (-0.28, -0.16, 1.80), (0.16, 0.04, 0.04), bevel=0.004)
            add_box(bm_cy, (0.22, -0.16, 1.80), (0.20, 0.04, 0.04), bevel=0.004)
            add_mapped_quad_slab(bm_pl, (0.0, -0.165, 1.66), 0.34, 0.14, 0.012)

            # Wrenched-open hinged steel door swung ~108 deg on right hinge (+X=+0.48, Y=-0.14)
            # Positioned cleanly inside X=[-0.62..+0.62], Y=[-0.28..+0.28]
            add_box(bm_nv, (-0.54, -0.04, 1.02), (0.055, 0.44, 1.36), bevel=0.008, rot_xyz=(0.0, 0.0, 0.34))
            add_box(bm_gm, (-0.52, -0.18, 1.02), (0.04, 0.12, 0.22), bevel=0.005, rot_xyz=(0.0, 0.0, 0.34))

            # Severed & frayed multi-strand armored cable harnesses bursting out onto deck (Z >= 0.018)
            cable_paths = [
                [(0.22, 0.08, 0.88), (0.26, -0.14, 0.68), (0.34, -0.22, 0.36), (0.44, -0.20, 0.035), (0.52, -0.14, 0.024)],
                [(0.12, 0.08, 0.84), (0.10, -0.16, 0.56), (0.18, -0.24, 0.24), (0.28, -0.24, 0.026)],
                [(-0.06, 0.08, 0.90), (-0.12, -0.18, 0.64), (-0.08, -0.22, 0.32), (0.02, -0.22, 0.028)],
                [(-0.22, 0.08, 0.72), (-0.28, -0.16, 0.46), (-0.24, -0.20, 0.18), (-0.14, -0.18, 0.024)],
                [(0.26, 0.06, 1.24), (0.32, -0.14, 1.06), (0.38, -0.18, 0.84)],
                [(0.04, 0.06, 1.22), (-0.02, -0.16, 1.02), (0.06, -0.20, 0.76)],
            ]
            for cp in cable_paths:
                add_tube_path(bm_cb, cp, 0.020, segs=8)
                # Exposed copper wire tip at severed end (clamped strictly >= Z=0.015)
                tip = cp[-1]
                add_cyl(bm_cu, (tip[0], tip[1], max(0.025, tip[2])), 0.012, 0.006, 0.040, segs=8, rot_xyz=(0.6, 0.4, 0.0))

            objs = [
                finalize_bm(bm_nv, "Relay_NavalSteel", mats["naval_steel"], smooth=False),
                finalize_bm(bm_gm, "Relay_Gunmetal", mats["dark_gunmetal"], smooth=False),
                finalize_bm(bm_cr, "Relay_Trim", mats["republic_crimson"], smooth=False),
                finalize_bm(bm_cu, "Relay_Copper", mats["copper_brass"], smooth=True),
                finalize_bm(bm_cb, "Relay_FrayedCables", mats["armored_cable"], smooth=True),
                finalize_bm(bm_am, "Relay_AmberLED", mats["aux_amber_lamp"], smooth=False),
                finalize_bm(bm_cy, "Relay_CyanLED", mats["aux_cyan_lamp"], smooth=False),
                finalize_bm(bm_pl, "Relay_Placard", mats["aurebesh_placard"], smooth=False, auto_uv=False),
            ]
            for o in objs:
                if o is not None:
                    for v in o.data.vertices:
                        if v.co.z < 0.0:
                            v.co.z = 0.0
                    o.data.update()
            export_asset("pr_har153_relay_cabinet", objs, flags)

        # ===================================================================
        # 4. pr_har153_catwalk_stanchion.glb (~1.64 x 0.36 x 1.24 m)
        # ===================================================================
        if only is None or "pr_har153_catwalk_stanchion" in only:
            reset_scene()
            mats, flags = build_scene_mats(tmp_dir, {
                "naval_steel": "Har153_Stanchion_NavalSteel",
                "dark_gunmetal": "Har153_Stanchion_Gunmetal",
                "republic_crimson": "Har153_Stanchion_CrimsonBand",
                "armored_cable": "Har153_Stanchion_DeckConduit",
                "aux_cyan_lamp": "Har153_Stanchion_CyanLamp",
                "aux_amber_lamp": "Har153_Stanchion_AmberBeacon",
            })
            bm_nv, bm_gm, bm_cr, bm_cb, bm_cy, bm_am = [bmesh.new() for _ in range(6)]

            # Twin deck-bolted mounting shoes & angled naval-steel stanchion posts
            for sx in (-0.64, 0.64):
                add_box(bm_gm, (sx, 0.0, 0.04), (0.34, 0.34, 0.08), bevel=0.01)
                for bx in (-0.12, 0.12):
                    for by in (-0.12, 0.12):
                        add_cyl(bm_nv, (sx + bx, by, 0.09), 0.020, 0.020, 0.035, segs=6)
                add_box(bm_nv, (sx, 0.02, 0.60), (0.14, 0.16, 1.06), bevel=0.014)
                add_box(bm_cr, (sx, 0.02, 0.42), (0.155, 0.175, 0.10), bevel=0.008)
                # Armored standby lamp hood atop each post + protective wire-cage ribs
                add_box(bm_gm, (sx, -0.02, 1.15), (0.20, 0.22, 0.16), bevel=0.012)
                add_box(bm_am, (sx, -0.10, 1.13), (0.14, 0.08, 0.10), bevel=0.006)
                for rz in (1.10, 1.16):
                    add_box(bm_gm, (sx, -0.145, rz), (0.17, 0.016, 0.014), bevel=0.002)
            # Horizontal guardrail, mid-height cyan standby strip bar & bolted deck power conduit
            add_cyl(bm_nv, (0.0, 0.02, 0.98), 0.034, 0.034, 1.36, segs=12, rot_xyz=(0.0, math.pi * 0.5, 0.0))
            add_box(bm_gm, (0.0, 0.02, 0.68), (1.22, 0.08, 0.12), bevel=0.008)
            add_box(bm_cy, (0.0, -0.025, 0.68), (1.06, 0.03, 0.055), bevel=0.004)
            # Armored deck-level cable conduit running through stanchion base clamps
            add_cyl(bm_cb, (0.0, 0.04, 0.15), 0.062, 0.062, 1.62, segs=14, rot_xyz=(0.0, math.pi * 0.5, 0.0))
            for cx in (-0.36, 0.0, 0.36):
                add_cyl(bm_gm, (cx, 0.04, 0.15), 0.080, 0.080, 0.05, segs=14, rot_xyz=(0.0, math.pi * 0.5, 0.0))

            objs = [
                finalize_bm(bm_nv, "Stanchion_NavalSteel", mats["naval_steel"], smooth=False),
                finalize_bm(bm_gm, "Stanchion_Gunmetal", mats["dark_gunmetal"], smooth=False),
                finalize_bm(bm_cr, "Stanchion_Crimson", mats["republic_crimson"], smooth=False),
                finalize_bm(bm_cb, "Stanchion_Conduit", mats["armored_cable"], smooth=True),
                finalize_bm(bm_cy, "Stanchion_CyanStrip", mats["aux_cyan_lamp"], smooth=False),
                finalize_bm(bm_am, "Stanchion_AmberBeacons", mats["aux_amber_lamp"], smooth=False),
            ]
            export_asset("pr_har153_catwalk_stanchion", objs, flags)

        # ===================================================================
        # 5. pr_har_ghost_duty_station.glb (~1.52 x 0.84 x 1.44 m)
        #    Abandoned Officer Duty Console + Tipped Swivel Chair + Coffee Mug + Datapad
        # ===================================================================
        if only is None or "pr_har_ghost_duty_station" in only:
            reset_scene()
            mats, flags = build_scene_mats(tmp_dir, {
                "naval_steel": "HarGhost_Duty_NavalSteel",
                "dark_gunmetal": "HarGhost_Duty_Gunmetal",
                "republic_crimson": "HarGhost_Duty_RepublicStripe",
                "naval_leather": "HarGhost_Duty_ChairLeather",
                "ceramic_mug": "HarGhost_Duty_CoffeeMug",
                "copper_brass": "HarGhost_Duty_StylusBrass",
                "ghost_screen": "HarGhost_Duty_ConsoleScreen",
                "aurebesh_datapad": "HarGhost_Duty_DatapadScreen",
            })
            bm_nv, bm_gm, bm_cr, bm_lt, bm_mg, bm_cu, bm_sc, bm_dp = [bmesh.new() for _ in range(8)]

            # Sloped Republic naval duty desk (anchored at Y=+0.14 so tipped chair sits at Y=-0.18)
            dx_c, dy_c = -0.10, 0.14
            # Pedestal legs & crossbar
            add_box(bm_gm, (dx_c - 0.56, dy_c, 0.40), (0.14, 0.48, 0.80), bevel=0.012)
            add_box(bm_gm, (dx_c + 0.56, dy_c, 0.40), (0.14, 0.48, 0.80), bevel=0.012)
            add_box(bm_nv, (dx_c, dy_c + 0.18, 0.42), (1.06, 0.08, 0.72), bevel=0.01)
            add_box(bm_cr, (dx_c, dy_c + 0.22, 0.62), (1.10, 0.04, 0.08), bevel=0.005)
            # Brushed steel desktop & angled tactile keybank bezel
            add_box(bm_nv, (dx_c, dy_c - 0.02, 0.82), (1.28, 0.56, 0.06), bevel=0.012)
            add_box(bm_gm, (dx_c - 0.14, dy_c + 0.06, 0.88), (0.58, 0.22, 0.07), bevel=0.008, rot_xyz=(0.24, 0.0, 0.0))
            # Armored CRT display hood & dying Canon Aurebesh status readout
            add_box(bm_nv, (dx_c - 0.14, dy_c + 0.14, 1.16), (0.72, 0.26, 0.52), bevel=0.016)
            add_box(bm_gm, (dx_c - 0.14, dy_c + 0.01, 1.18), (0.64, 0.06, 0.42), bevel=0.008)
            add_mapped_quad_slab(bm_sc, (dx_c - 0.14, dy_c - 0.025, 1.18), 0.56, 0.34, 0.014, rot_xyz=(-0.08, 0.0, 0.0))
            # Side comm-handset cradle on console right
            add_box(bm_gm, (dx_c + 0.44, dy_c + 0.12, 0.94), (0.18, 0.20, 0.18), bevel=0.01)

            # Abandoned ceramic Republic coffee mug (with recessed dark coffee inside + C-handle!)
            mx_p, my_p, mz_p = dx_c + 0.36, dy_c - 0.12, 0.85
            add_cyl(bm_mg, (mx_p, my_p, mz_p + 0.052), 0.044, 0.042, 0.104, segs=16)
            add_cyl(bm_gm, (mx_p, my_p, mz_p + 0.098), 0.036, 0.036, 0.012, segs=14)  # dark coffee surface
            add_box(bm_mg, (mx_p + 0.052, my_p, mz_p + 0.054), (0.026, 0.014, 0.056), bevel=0.004)  # mug handle

            # Left-behind Canon Aurebesh officer manifest datapad + brass rank stylus on desk
            add_box(bm_gm, (dx_c + 0.16, dy_c - 0.14, 0.862), (0.20, 0.26, 0.022), bevel=0.005, rot_xyz=(0.0, 0.0, 0.28))
            add_mapped_quad_slab(
                bm_dp,
                (dx_c + 0.16, dy_c - 0.14, 0.875),
                0.15,
                0.19,
                0.008,
                rot_xyz=(math.pi * 0.5, 0.0, 0.28),
            )
            add_cyl(bm_cu, (dx_c - 0.48, dy_c - 0.14, 0.862), 0.012, 0.012, 0.16, segs=10, rot_xyz=(math.pi * 0.5, 0.0, -0.52))

            # Tipped-over Republic swivel duty chair lying naturally on its SIDE in front-right of desk
            # Both backrest side, seat side, and caster base rest flush on deck Z=0.000 with compact Y depth!
            bm_ch_gm = bmesh.new()
            bm_ch_lt = bmesh.new()
            ch_rot = (0.18, 1.48, -0.42)
            ch_m = xform_mat((0.18, -0.36, 0.24), ch_rot)
            def ch_box(lpos, lsz, bm_tgt, bev=0.01):
                wp = ch_m @ Vector(lpos)
                we = ch_m.to_euler("XYZ")
                add_box(bm_tgt, (wp.x, wp.y, wp.z), lsz, bevel=bev, rot_xyz=(we.x, we.y, we.z))
            def ch_cyl(lpos, r1, r2, dp, bm_tgt, lrot=(0.0, 0.0, 0.0)):
                m2 = ch_m @ xform_mat(lpos, lrot)
                we = m2.to_euler("XYZ")
                add_cyl(bm_tgt, (m2.translation.x, m2.translation.y, m2.translation.z), r1, r2, dp, segs=12, rot_xyz=(we.x, we.y, we.z))
            # Pneumatic shaft & 4-spoke caster base
            ch_cyl((0.0, 0.0, -0.18), 0.036, 0.036, 0.30, bm_ch_gm)
            for ang in (0.0, math.pi * 0.5, math.pi, math.pi * 1.5):
                m_leg = ch_m @ xform_mat((0.0, 0.0, -0.30), (0.0, 0.0, ang)) @ xform_mat((0.12, 0.0, 0.0))
                we = m_leg.to_euler("XYZ")
                add_box(bm_ch_gm, (m_leg.translation.x, m_leg.translation.y, m_leg.translation.z), (0.24, 0.042, 0.038), bevel=0.006, rot_xyz=(we.x, we.y, we.z))
            # Contoured dark leather seat cushion & curved lumbar backrest + steel support spine
            ch_box((0.0, 0.0, 0.0), (0.42, 0.42, 0.082), bm_ch_lt, bev=0.020)
            ch_box((0.0, 0.19, 0.22), (0.085, 0.048, 0.40), bm_ch_gm, bev=0.008)
            ch_box((0.0, 0.16, 0.34), (0.40, 0.075, 0.32), bm_ch_lt, bev=0.018)
            # Ground ONLY the tipped chair cleanly onto deck Z=0.000, then merge into desk materials
            ch_min_z = min(min(v.co.z for v in bm_ch_gm.verts), min(v.co.z for v in bm_ch_lt.verts))
            for bm_c, bm_dst in ((bm_ch_gm, bm_gm), (bm_ch_lt, bm_lt)):
                for v in bm_c.verts:
                    v.co.z -= ch_min_z
                me_c = bpy.data.meshes.new("_tmp_ch")
                bm_c.to_mesh(me_c)
                bm_c.free()
                bm_dst.from_mesh(me_c)
                bpy.data.meshes.remove(me_c)

            objs = [
                finalize_bm(bm_nv, "Duty_NavalSteel", mats["naval_steel"], smooth=False),
                finalize_bm(bm_gm, "Duty_Gunmetal", mats["dark_gunmetal"], smooth=False),
                finalize_bm(bm_cr, "Duty_CrimsonStripe", mats["republic_crimson"], smooth=False),
                finalize_bm(bm_lt, "Duty_ChairLeather", mats["naval_leather"], smooth=True),
                finalize_bm(bm_mg, "Duty_CoffeeMug", mats["ceramic_mug"], smooth=True),
                finalize_bm(bm_cu, "Duty_Stylus", mats["copper_brass"], smooth=True),
                finalize_bm(bm_sc, "Duty_ConsoleScreen", mats["ghost_screen"], smooth=False, auto_uv=False),
                finalize_bm(bm_dp, "Duty_DatapadScreen", mats["aurebesh_datapad"], smooth=False, auto_uv=False),
            ]
            export_asset("pr_har_ghost_duty_station", objs, flags)

        # ===================================================================
        # 6. pr_har_ghost_trooper_kit.glb (~0.86 x 0.60 x 0.70 m)
        #    Left-Behind 3951 BBY Republic Trooper Helmet + Propped Field Pack + Crate
        # ===================================================================
        if only is None or "pr_har_ghost_trooper_kit" in only:
            reset_scene()
            mats, flags = build_scene_mats(tmp_dir, {
                "trooper_ochre": "HarGhost_Trooper_HelmetArmor",
                "tactical_canvas": "HarGhost_Trooper_FieldPack",
                "naval_leather": "HarGhost_Trooper_VisorStraps",
                "dark_gunmetal": "HarGhost_Trooper_CrateHardware",
                "naval_steel": "HarGhost_Trooper_BucklesComlink",
                "republic_crimson": "HarGhost_Trooper_UnitStripe",
            })
            bm_tr, bm_cv, bm_lt, bm_gm, bm_nv, bm_cr = [bmesh.new() for _ in range(6)]

            # Battered military supply foot-case at rear-left (grounding anchor for propped pack)
            add_box(bm_gm, (-0.16, 0.12, 0.125), (0.48, 0.30, 0.25), bevel=0.018, rot_xyz=(0.0, 0.0, 0.08))
            add_box(bm_nv, (-0.16, 0.12, 0.245), (0.44, 0.26, 0.03), bevel=0.008, rot_xyz=(0.0, 0.0, 0.08))
            for lx_c in (-0.30, -0.02):
                add_box(bm_nv, (lx_c, -0.035, 0.19), (0.055, 0.025, 0.075), bevel=0.004)
            add_box(bm_cr, (-0.16, -0.032, 0.12), (0.34, 0.018, 0.042), bevel=0.003)

            # Propped Republic Tactical Field Pack leaning back against crate/bulkhead
            pk_m = xform_mat((-0.14, 0.06, 0.42), (-0.22, 0.06, 0.16))
            def pk_box(lpos, lsz, bm_tgt, bev=0.02):
                wp = pk_m @ Vector(lpos)
                we = pk_m.to_euler("XYZ")
                add_box(bm_tgt, (wp.x, wp.y, wp.z), lsz, bevel=bev, rot_xyz=(we.x, we.y, we.z))
            def pk_cyl(lpos, r, dp, bm_tgt, lrot=(0.0, math.pi * 0.5, 0.0)):
                m2 = pk_m @ xform_mat(lpos, lrot)
                we = m2.to_euler("XYZ")
                add_cyl(bm_tgt, (m2.translation.x, m2.translation.y, m2.translation.z), r, r, dp, segs=14, rot_xyz=(we.x, we.y, we.z))
            # Main haversack body + top flap + twin front ammo pouches
            pk_box((0.0, 0.0, 0.0), (0.36, 0.20, 0.46), bm_cv, bev=0.038)
            pk_box((0.0, -0.01, 0.20), (0.37, 0.22, 0.11), bm_cv, bev=0.028)
            pk_box((-0.10, -0.11, -0.06), (0.13, 0.08, 0.17), bm_cv, bev=0.018)
            pk_box((0.10, -0.11, -0.06), (0.13, 0.08, 0.17), bm_cv, bev=0.018)
            # Dark webbing cinch straps & brushed steel buckles
            for sx_s in (-0.10, 0.10):
                pk_box((sx_s, -0.105, 0.06), (0.034, 0.022, 0.36), bm_lt, bev=0.004)
                pk_box((sx_s, -0.120, 0.06), (0.044, 0.026, 0.046), bm_nv, bev=0.004)
            # Rolled olive bedroll strapped atop pack
            pk_cyl((0.0, 0.02, 0.29), 0.072, 0.40, bm_cv)

            # Authentic 3951 BBY Republic Trooper Combat Helmet canted slightly on deck at (+0.23, -0.06)
            hm_m = xform_mat((0.23, -0.06, 0.14), (0.16, -0.22, -0.44))
            def hm_sph(lpos, rads, bm_tgt):
                m2 = hm_m @ xform_mat(lpos)
                we = m2.to_euler("XYZ")
                add_sphere(bm_tgt, (m2.translation.x, m2.translation.y, m2.translation.z), rads, segs=18, rings=12, rot_xyz=(we.x, we.y, we.z))
            def hm_box(lpos, lsz, bm_tgt, bev=0.014, lrot=(0.0, 0.0, 0.0)):
                m2 = hm_m @ xform_mat(lpos, lrot)
                we = m2.to_euler("XYZ")
                add_box(bm_tgt, (m2.translation.x, m2.translation.y, m2.translation.z), lsz, bevel=bev, rot_xyz=(we.x, we.y, we.z))
            # Domed ochre-bronze Republic trooper shell + dorsal crest fin + crimson unit stripe
            hm_sph((0.0, 0.0, 0.02), (0.145, 0.165, 0.140), bm_tr)
            hm_box((0.0, 0.02, 0.135), (0.032, 0.21, 0.048), bm_cr, bev=0.008)
            # Flared cheek-guard mandibles & neck-collar rim
            hm_box((-0.115, -0.03, -0.045), (0.048, 0.145, 0.115), bm_tr, bev=0.012, lrot=(0.0, 0.18, 0.14))
            hm_box((0.115, -0.03, -0.045), (0.048, 0.145, 0.115), bm_tr, bev=0.012, lrot=(0.0, -0.18, -0.14))
            hm_box((0.0, 0.095, -0.055), (0.21, 0.07, 0.09), bm_tr, bev=0.014)
            # Recessed dark smoky polycarbonate brow visor + ear comm-pods
            hm_sph((0.0, -0.055, -0.01), (0.125, 0.125, 0.068), bm_lt)
            hm_box((0.0, -0.135, 0.048), (0.21, 0.055, 0.028), bm_gm, bev=0.006, lrot=(-0.18, 0.0, 0.0))
            for ex in (-0.145, 0.145):
                m_e = hm_m @ xform_mat((ex, 0.01, -0.02), (0.0, math.pi * 0.5, 0.0))
                we = m_e.to_euler("XYZ")
                add_cyl(bm_nv, (m_e.translation.x, m_e.translation.y, m_e.translation.z), 0.038, 0.034, 0.042, segs=12, rot_xyz=(we.x, we.y, we.z))

            # Dropped tactical comlink cylinder & spare power cell resting on deck
            add_cyl(bm_nv, (0.08, -0.22, 0.022), 0.020, 0.018, 0.13, segs=10, rot_xyz=(math.pi * 0.5, 0.0, 0.72))
            add_box(bm_gm, (0.36, -0.21, 0.024), (0.085, 0.046, 0.046), bevel=0.006, rot_xyz=(0.0, 0.0, -0.35))

            objs = [
                finalize_bm(bm_tr, "Trooper_HelmetArmor", mats["trooper_ochre"], smooth=True),
                finalize_bm(bm_cv, "Trooper_FieldPack", mats["tactical_canvas"], smooth=True),
                finalize_bm(bm_lt, "Trooper_VisorStraps", mats["naval_leather"], smooth=True),
                finalize_bm(bm_gm, "Trooper_Crate", mats["dark_gunmetal"], smooth=False),
                finalize_bm(bm_nv, "Trooper_Hardware", mats["naval_steel"], smooth=False),
                finalize_bm(bm_cr, "Trooper_UnitStripe", mats["republic_crimson"], smooth=False),
            ]
            all_min_z = min(min(v.co.z for v in o.data.vertices) for o in objs if o is not None)
            if all_min_z < 0.0:
                for o in objs:
                    if o is not None:
                        for v in o.data.vertices:
                            v.co.z -= all_min_z
                        o.data.update()
            export_asset("pr_har_ghost_trooper_kit", objs, flags)

        # ===================================================================
        # 7. pr_har_ghost_emerg_panel.glb (~1.08 x 0.22 x 1.94 m, colliders=[])
        #    Ultra-Slim Wall Dying Auxiliary Emergency Strip + Exposed Conduit Box
        # ===================================================================
        if only is None or "pr_har_ghost_emerg_panel" in only:
            reset_scene()
            mats, flags = build_scene_mats(tmp_dir, {
                "naval_steel": "HarGhost_Emerg_NavalSteel",
                "dark_gunmetal": "HarGhost_Emerg_Gunmetal",
                "republic_crimson": "HarGhost_Emerg_CrimsonTrim",
                "armored_cable": "HarGhost_Emerg_ExposedWires",
                "copper_brass": "HarGhost_Emerg_Terminals",
                "aux_amber_lamp": "HarGhost_Emerg_AmberStrip",
                "aurebesh_placard": "HarGhost_Emerg_DeckPlacard",
            })
            bm_nv, bm_gm, bm_cr, bm_cb, bm_cu, bm_am, bm_pl = [bmesh.new() for _ in range(7)]

            # Slim bolted bulkhead backplate grounded cleanly to Z=0.000
            add_box(bm_nv, (0.0, 0.075, 0.96), (1.04, 0.055, 1.92), bevel=0.01)
            add_box(bm_gm, (0.0, 0.06, 0.06), (1.06, 0.09, 0.12), bevel=0.01)  # deck kick-plate
            add_box(bm_cr, (0.0, 0.042, 1.54), (0.98, 0.025, 0.07), bevel=0.004)
            # Twin vertical armored steel conduit trunking pipes along margins
            for sx in (-0.42, 0.42):
                add_cyl(bm_gm, (sx, 0.025, 0.98), 0.032, 0.032, 1.84, segs=12)
                for cz in (0.30, 0.86, 1.42, 1.82):
                    add_box(bm_nv, (sx, 0.032, cz), (0.095, 0.065, 0.035), bevel=0.004)
            # Upper caged horizontal dying amber emergency light strip (Z=1.66..1.84)
            add_box(bm_gm, (0.0, 0.015, 1.74), (0.68, 0.095, 0.16), bevel=0.01)
            add_box(bm_am, (0.0, -0.025, 1.74), (0.58, 0.045, 0.09), bevel=0.006)
            for gx in (-0.22, -0.11, 0.0, 0.11, 0.22):
                add_box(bm_gm, (gx, -0.055, 1.74), (0.018, 0.022, 0.14), bevel=0.002)
            # Mid-height popped-open conduit junction box + terminal blocks + hanging insulated wires
            add_box(bm_gm, (0.0, 0.015, 1.12), (0.52, 0.095, 0.42), bevel=0.01)
            # Popped-open cover lid hanging ajar at lower hinge
            add_box(bm_nv, (0.0, -0.06, 0.80), (0.48, 0.028, 0.28), bevel=0.005, rot_xyz=(0.48, 0.0, 0.0))
            for tx in (-0.14, 0.0, 0.14):
                add_box(bm_cu, (tx, -0.015, 1.16), (0.055, 0.04, 0.14), bevel=0.004)
            for wx0, wx1 in ((-0.14, -0.02), (0.0, 0.14), (-0.08, 0.10)):
                add_tube_path(
                    bm_cb,
                    [(wx0, -0.02, 1.14), ((wx0 + wx1) * 0.5, -0.095, 0.98), (wx1, -0.02, 1.08)],
                    0.013,
                    segs=8,
                )
            # Canon Aurebesh deck-sector placard at Z=1.42
            add_mapped_quad_slab(bm_pl, (0.0, 0.040, 1.42), 0.36, 0.14, 0.012)

            objs = [
                finalize_bm(bm_nv, "Emerg_NavalSteel", mats["naval_steel"], smooth=False),
                finalize_bm(bm_gm, "Emerg_Gunmetal", mats["dark_gunmetal"], smooth=False),
                finalize_bm(bm_cr, "Emerg_Crimson", mats["republic_crimson"], smooth=False),
                finalize_bm(bm_cb, "Emerg_Wires", mats["armored_cable"], smooth=True),
                finalize_bm(bm_cu, "Emerg_Terminals", mats["copper_brass"], smooth=False),
                finalize_bm(bm_am, "Emerg_AmberStrip", mats["aux_amber_lamp"], smooth=False),
                finalize_bm(bm_pl, "Emerg_Placard", mats["aurebesh_placard"], smooth=False, auto_uv=False),
            ]
            export_asset("pr_har_ghost_emerg_panel", objs, flags)

        # ===================================================================
        # 8. pr_har_ghost_coolant_haze.glb (~1.96 x 1.04 x 0.82 m, colliders=[])
        #    Flush Walkable Deck Vent Grate + Soft Translucent BLEND Coolant Haze Cards
        # ===================================================================
        if only is None or "pr_har_ghost_coolant_haze" in only:
            reset_scene()
            mats, flags = build_scene_mats(tmp_dir, {
                "deck_grate": "HarGhost_DeckGrate",
                "dark_gunmetal": "HarGhost_VentFrame",
                "coolant_vapor": "Ghost_Coolant_Haze",
            })
            bm_gr, bm_gm, bm_hz = [bmesh.new() for _ in range(3)]

            # Flush walkable bolted deck vent bezel sitting cleanly at Z=0.008..0.030m (0 Z-fight!)
            add_box(bm_gm, (0.0, 0.0, 0.018), (1.38, 0.68, 0.020), bevel=0.005)
            add_box(bm_gr, (0.0, 0.0, 0.024), (1.24, 0.54, 0.012), bevel=0.002)
            for lx_g in np.linspace(-0.52, 0.52, 9):
                add_box(bm_gm, (float(lx_g), 0.0, 0.027), (0.024, 0.52, 0.010), bevel=0.002)
            # Corner hex bolts flush with bezel
            for bx in (-0.64, 0.64):
                for by in (-0.29, 0.29):
                    add_cyl(bm_gm, (bx, by, 0.030), 0.018, 0.018, 0.008, segs=6)
            # 3 softly layered low-deck translucent BLEND coolant mist cards (Z=0.04..0.82m)
            add_vapor_card(bm_hz, (0.0, 0.0, 0.42), 1.88, 0.76, rot_xyz=(0.0, 0.0, 0.08))
            add_vapor_card(bm_hz, (0.04, -0.06, 0.44), 1.72, 0.72, rot_xyz=(0.0, 0.0, -0.52))
            add_vapor_card(bm_hz, (-0.06, 0.06, 0.40), 1.66, 0.68, rot_xyz=(0.0, 0.0, 0.64))

            objs = [
                finalize_bm(bm_gr, "CoolantHaze_Grate", mats["deck_grate"], smooth=False),
                finalize_bm(bm_gm, "CoolantHaze_Frame", mats["dark_gunmetal"], smooth=False),
                finalize_bm(bm_hz, "CoolantHaze_MistCards", mats["coolant_vapor"], smooth=False, auto_uv=False),
            ]
            export_asset("pr_har_ghost_coolant_haze", objs, flags)


# ---------------------------------------------------------------------------
# CLI Entry Point
# ---------------------------------------------------------------------------

def main() -> None:
    argv = sys.argv
    if "--" in argv:
        argv = argv[argv.index("--") + 1 :]
    else:
        argv = argv[1:]

    ap = argparse.ArgumentParser(description="Wave 7C Track 13: 153har Engine Bays & Harbinger Ghost Ship Builder")
    ap.add_argument("--pack-dir", type=Path, default=REPO_ROOT / "pack")
    ap.add_argument("--kotor-dir", type=Path, default=DEFAULT_KOTOR_DIR)
    ap.add_argument("--only", nargs="*", default=None, help="Optional subset of GLB stems to build in Blender")
    ap.add_argument("--check-mdl-clearances", action="store_true", help="Run exact 13-axis SAT retail .mdl + .wok + .git check")
    ap.add_argument("--emit-toml", type=Path, default=None, help="Emit pure-ASCII harbinger_ghost_ship_fragment.toml")
    args = ap.parse_args(argv)

    in_blender = False
    try:
        import bpy  # noqa: F401
        in_blender = True
    except ImportError:
        in_blender = False

    if in_blender:
        only_set = set(args.only) if args.only else None
        build_all_glbs(args.pack_dir, only=only_set)

    if args.check_mdl_clearances or args.emit_toml is not None:
        mod_rooms = verify_mdl_clearances(args.pack_dir, args.kotor_dir)
        if args.emit_toml is not None:
            emit_fragment_toml(args.emit_toml, mod_rooms)


if __name__ == "__main__":
    main()
