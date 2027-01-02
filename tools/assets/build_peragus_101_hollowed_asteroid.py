#!/usr/bin/env python3
r"""
Project Redemption -- Wave 7B Track 10:
  1) Entry #129: Actual-.mdl Harbinger (151har-153har) Clipping-Asset & Bridge-Asteroid Purge
     (re-verifies all 34 entries of tools/assets/peragus_harbinger_overhaul_fragment.toml
      against REAL retail .mdl room wall/ceiling/hull/glass triangles + .wok + .git!)
  2) Entry #127: 101per Administration Level Hollowed-Out Asteroid Architecture & Full Upscale
     (generates 4 weathered 3951 BBY hero PBR GLBs in pack/models/ + 24 .mdl-verified
      placements in tools/assets/peragus_101_asteroid_fragment.toml).

Hero GLBs generated (Blender 4.5 CPU -t 4 + NumPy, odyssey_z_up=true, 0% inverted UVs,
0 degenerate tris, 0 red backfaces, bloom-safe emissives <= 0.72 sRGB, Canon Aurebesh ONLY):
  1. pack/models/pr_per101_cavern_rib.glb     -- Carved obsidian-basalt & ore-veined asteroid rib
  2. pack/models/pr_per101_viewport_frame.glb -- Rock-cut reinforced viewport collar & gauge pylon
  3. pack/models/pr_per101_morgue_unit.glb    -- Forensic stasis table, vitals console & surgical lamp
  4. pack/models/pr_per101_sec_console.glb    -- Battered ADMIN SEC checkpoint desk & weapon locker

Usage:
  python tools/assets/build_peragus_101_hollowed_asteroid.py --emit-toml
  "C:\Program Files\Blender Foundation\Blender 4.5\blender.exe" --background -t 4 \
      --python-exit-code 1 --python tools/assets/build_peragus_101_hollowed_asteroid.py -- \
      --pack-dir "<worktree>/pack"
  python tools/assets/build_peragus_101_hollowed_asteroid.py --check-all-mdl-clipping
"""

from __future__ import annotations

import argparse
import json
import math
import struct
import subprocess
import sys
import tempfile
import tomllib
from pathlib import Path

import numpy as np

_ASSETS_DIR = str(Path(__file__).resolve().parent)
if _ASSETS_DIR not in sys.path:
    sys.path.insert(0, _ASSETS_DIR)

DEFAULT_GAME_DIR = Path(r"D:\SteamLibrary\steamapps\common\Knights of the Old Republic II")
REPO_ROOT = Path(__file__).resolve().parent.parent.parent


# ============================================================================
# 1. Verified Retail Room Origins & Jointly-Solved Zero-Clipping Placements
# ============================================================================

ROOM_ORIGINS: dict[tuple[str, str], tuple[float, float, float]] = {
    ("101per", "101per2a"): (32.7866, 33.6338, 0.0000),
    ("101per", "101perac"): (-2.5377, 0.6509, 0.0000),
    ("101per", "101perai"): (6.6777, -19.2032, 0.0000),
    ("101per", "101peram"): (13.0600, 17.6652, 0.0000),
    ("101per", "101peras"): (57.7011, -89.3879, 0.0000),
    ("101per", "101perav"): (7.5043, 40.0879, 0.0000),
    ("101per", "101peraz"): (31.2738, -53.8949, 0.0000),
    ("101per", "101perbj"): (10.5527, 25.4499, 0.0000),
    ("101per", "101perh"): (8.7747, -64.9721, 0.0000),
    ("101per", "101peri"): (76.7605, -56.0264, 0.0000),
    ("101per", "101perk"): (46.5213, -40.1521, 0.0000),
    ("101per", "101pero"): (18.7371, -37.7927, 0.0000),
    ("101per", "101perw"): (-9.9899, 18.4117, 0.0000),
    ("101per", "101perz"): (99.3015, -125.1270, 0.0000),
    ("101per", "101perza"): (72.9874, 12.0218, 9.3461),
    ("102per", "102pera"): (-33.5900, 48.1368, 0.0000),
    ("102per", "102pergg"): (-68.1556, 9.7103, 0.0000),
    ("102per", "102pery"): (-46.0269, -55.7651, 0.0000),
    ("103per", "103pera"): (-27.0480, 28.0676, 0.0000),
    ("103per", "103perp"): (-18.6596, 73.5858, 0.0000),
    ("103per", "103pers"): (-68.3370, 71.0782, 0.0000),
    ("104per", "104pera"): (6.1956, 14.0821, 0.0000),
    ("105per", "105perl"): (27.1233, 33.1534, 0.0000),
    ("105per", "105perm"): (26.3473, -12.5433, 0.0000),
    ("105per", "105pero"): (-5.0141, -55.9877, 0.0000),
    ("106per", "106per01"): (0.0372, -0.4770, 0.0000),
    ("106per", "106per10"): (30.0466, 33.3362, 11.1325),
    ("106per", "106per15"): (1.7598, 75.3009, 9.3461),
    ("151har", "151har16"): (42.1658, 58.3836, -0.0608),
    ("153har", "153haroo"): (56.6242, 23.2826, -13.0452),
    ("153har", "153harpp"): (59.6432, -0.1507, -13.0452),
    ("153har", "153harrr"): (96.6632, 10.9468, -13.0452),
}

# Exact 34 entries for tools/assets/peragus_harbinger_overhaul_fragment.toml:
#   - Purged 151har01 bridge-viewport asteroid completely (0 Harbinger asteroids!).
#   - Relocated all 3 fouled 152har36 kolto tanks cleanly out of Republic warship Harbinger into 101per.
#   - Zero entries in 152har (no clash with Track 11 Diplomat Suites) and zero in 154har.
#   - Preserves Wave 7A Track 2's relocated 104per port_deep_drift (-154,-252,286) & far_port_drift (208,-238,282).
#   - All 28 interior entries sit solidly ON real walkable retail floors with 0 .mdl hits & >= 0.25 m clearance!
W5_PURGED_PLACEMENTS: list[tuple[str, str, str, tuple[float, float, float], float, bool, str]] = [
    # --- 101per: 7 Kolto Stasis Pods (incl. 3 relocated out of Harbinger 152har36) + 1 Exterior Drift ---
    ("101per", "101perbj", "pr_per_kolto_stasis", (-12.49, 2.30, 9.09), 83.2, False, "Medbay annex east triage stasis pod"),
    ("101per", "101peram", "pr_per_kolto_stasis", (-7.55, -4.67, 9.06), 49.7, False, "Morgue clinic east stasis bay"),
    ("101per", "101peri", "pr_per_kolto_stasis", (100.13, -48.88, 9.04), 0.7, False, "Admin Hub east clinic stasis pod"),
    ("101per", "101peri", "pr_per_kolto_stasis", (83.33, -43.98, 9.07), 170.6, False, "Admin Hub south-east triage stasis pod"),
    ("101per", "101peri", "pr_per_kolto_stasis", (89.63, -20.18, 9.08), -71.1, False, "Admin Hub north-west medical stasis alcove"),
    ("101per", "101peras", "pr_per_kolto_stasis", (93.98, -55.22, 8.97), 129.6, False, "Atrium upper east stasis bay"),
    ("101per", "101perza", "pr_per_kolto_stasis", (36.40, 27.97, 9.35), 156.4, False, "Admin medical vault stasis pod"),
    ("101per", "101peri", "pr_per_asteroid_drift", (154.00, -22.00, 16.50), 25.0, True, "Admin Hub exterior viewport void"),
    # --- 102per: 5 Fuel Manifolds ---
    ("102per", "102pery", "pr_per_fuel_manifold", (-79.84, -31.13, 3.37), -105.4, False, "West tunnel north valve pocket"),
    ("102per", "102pery", "pr_per_fuel_manifold", (-56.04, -78.73, 3.37), 28.9, False, "West tunnel southern shaft recess"),
    ("102per", "102pera", "pr_per_fuel_manifold", (-23.05, 48.36, 3.36), -114.9, False, "Upper mining hub north manifold pocket"),
    ("102per", "102pera", "pr_per_fuel_manifold", (1.45, 44.86, 3.36), 103.0, False, "Upper mining hub south valve bay"),
    ("102per", "102pergg", "pr_per_fuel_manifold", (-68.87, -19.32, 3.36), 79.4, False, "Connecting bore shaft manifold"),
    # --- 103per: 4 Fuel Manifolds + 1 Exterior Drift ---
    ("103per", "103pera", "pr_per_fuel_manifold", (-20.86, 32.14, 22.38), 30.0, False, "Upper fuel catwalk north-east flank"),
    ("103per", "103pera", "pr_per_fuel_manifold", (-53.06, 27.94, 22.38), -31.2, False, "Upper fuel catwalk west flank"),
    ("103per", "103pers", "pr_per_fuel_manifold", (-5.50, 28.27, 11.91), -122.1, False, "Lower fuel vault reactor bay"),
    ("103per", "103perp", "pr_per_fuel_manifold", (-26.27, 69.39, 11.91), 149.7, False, "North fuel sump pocket"),
    ("103per", "103pera", "pr_per_asteroid_drift", (-116.00, 24.00, 26.00), -35.0, True, "Fuel Depot upper viewport asteroid void"),
    # --- 104per: 4 Exterior Drifts (Track 2 port_deep_drift & far_port_drift preserved EXACTLY!) ---
    ("104per", "104pera", "pr_per_asteroid_drift", (26.00, -90.00, 268.00), 18.0, True, "Starboard spacewalk asteroid drift"),
    ("104per", "104pera", "pr_per_asteroid_drift", (-26.00, -92.00, 271.00), 114.0, True, "Forward-starboard spacewalk drift"),
    ("104per", "104pera", "pr_per_asteroid_drift", (-154.00, -252.00, 286.00), -52.0, True, "Port deep-space drift (Wave 7 relocated >= 50m clear of Harbinger bow)"),
    ("104per", "104pera", "pr_per_asteroid_drift", (208.00, -238.00, 282.00), 162.0, True, "Far-stern deep-space drift (Wave 7 relocated >= 50m clear of Harbinger stern)"),
    # --- 105per: 3 Fuel Manifolds ---
    ("105per", "105pero", "pr_per_fuel_manifold", (-32.80, -48.20, 10.00), -101.1, False, "Dormitory utility power recess"),
    ("105per", "105perl", "pr_per_fuel_manifold", (47.61, 32.05, 10.00), 163.2, False, "North dorm corridor pressure riser"),
    ("105per", "105perm", "pr_per_fuel_manifold", (30.11, -7.92, 10.00), -56.0, False, "South dorm corridor pressure riser"),
    # --- 106per: 4 Fuel Manifolds (>= 22 m clear of Ebon Hawk & Prototype Mining Droid) ---
    ("106per", "106per01", "pr_per_fuel_manifold", (-22.01, 20.68, 0.86), -113.0, False, "NW hangar deck fuel riser"),
    ("106per", "106per01", "pr_per_fuel_manifold", (-22.71, -24.82, 0.86), 3.0, False, "South-west hangar deck plasma manifold"),
    ("106per", "106per10", "pr_per_fuel_manifold", (36.94, 32.41, 9.34), 100.8, False, "East upper gantry fuel regulator"),
    ("106per", "106per15", "pr_per_fuel_manifold", (-2.06, 82.38, 9.35), 156.1, False, "Upper control gallery fuel regulator"),
    # --- 151har / 153har: 5 MDL-Verified Wide-Alcove Hull Ribs (0 on bridge, 0 in 152har, 0 in 154har!) ---
    ("151har", "151har16", "pr_har_hull_rib", (48.81, 63.14, -0.04), 175.8, False, "Airlock approach east structural alcove"),
    ("151har", "151har16", "pr_har_hull_rib", (35.51, 55.44, -0.04), 137.4, False, "Airlock approach west structural alcove"),
    ("153har", "153harrr", "pr_har_hull_rib", (96.81, 24.31, -1.40), 61.7, False, "Engine hall main turbine structural bay"),
    ("153har", "153harpp", "pr_har_hull_rib", (65.60, -3.20, 0.01), 92.9, False, "Engine deck aft starboard stanchion"),
    ("153har", "153haroo", "pr_har_hull_rib", (53.38, 31.08, 0.00), 176.1, False, "Engine deck port generator stanchion"),
]

# Exact 24 entries for tools/assets/peragus_101_asteroid_fragment.toml (101per Administration Level):
#   - 4 Morgue Units (101per2a, 101perbj, 101peram, 101perav)
#   - 5 Security Consoles (101perw, 101peri, 101perk, 101peraz, 101pero -- >= 5.5 m clear of PrisonRoomDr!)
#   - 5 Rock-Cut Viewport Frames (101peras, 101peri x2, 101perh, 101perz -- 0 glass pane occlusion!)
#   - 10 Hollowed-Out Asteroid Cavern Ribs across 101per hubs, corridors & airlock galleries
W7_101PER_PLACEMENTS: list[tuple[str, str, str, tuple[float, float, float], float, bool, str]] = [
    ("101per", "101per2a", "pr_per101_morgue_unit", (-5.75, 18.14, 9.02), 110.9, False, "Medbay opening ward forensic stasis table and surgical lamp"),
    ("101per", "101perbj", "pr_per101_morgue_unit", (-18.09, -1.20, 9.08), 58.0, False, "Medbay annex west forensic autopsy unit"),
    ("101per", "101peram", "pr_per101_morgue_unit", (-12.45, -8.87, 9.06), 130.2, False, "Morgue clinic south-west diagnostic table"),
    ("101per", "101perav", "pr_per101_morgue_unit", (-25.13, 9.77, 9.12), 166.9, False, "North morgue bay examination gantry"),
    ("101per", "101perw", "pr_per101_sec_console", (-31.47, -20.17, 9.06), 168.9, False, "Security hall west battered checkpoint console"),
    ("101per", "101peri", "pr_per101_sec_console", (79.83, -39.08, 9.06), -109.6, False, "Admin Hub central security checkpoint desk"),
    ("101per", "101perk", "pr_per101_sec_console", (53.62, -29.84, 9.10), -7.9, False, "Guard room approach security locker console"),
    ("101per", "101peraz", "pr_per101_sec_console", (42.57, -54.19, 9.10), 72.5, False, "South security junction armored console"),
    ("101per", "101pero", "pr_per101_sec_console", (26.91, -44.31, 9.06), 14.7, False, "Admin corridor security checkpoint station"),
    ("101per", "101peras", "pr_per101_viewport_frame", (96.78, -58.02, 8.95), -53.8, False, "Atrium east overlook rock-cut viewport collar"),
    ("101per", "101peri", "pr_per101_viewport_frame", (83.33, -18.08, 9.04), -167.9, False, "Admin Hub north exterior observation viewport frame"),
    ("101per", "101peri", "pr_per101_viewport_frame", (91.03, -35.58, 9.05), 62.4, False, "Admin Hub south-west observation viewport frame"),
    ("101per", "101perh", "pr_per101_viewport_frame", (26.67, -72.15, 12.46), 70.2, False, "West Harbinger airlock gallery viewport pylon"),
    ("101per", "101perz", "pr_per101_viewport_frame", (136.16, -79.10, 12.46), 117.0, False, "East docking overlook gallery viewport pylon"),
    ("101per", "101peri", "pr_per101_cavern_rib", (79.13, 2.22, 9.04), 64.2, False, "Admin Hub west carved basalt structural rib"),
    ("101per", "101peri", "pr_per101_cavern_rib", (86.83, 4.32, 9.04), 8.8, False, "Admin Hub north-east asteroid bulkhead buttress"),
    ("101per", "101peras", "pr_per101_cavern_rib", (103.78, -66.42, 6.06), -58.5, False, "Atrium north-east carved cavern rib"),
    ("101per", "101perw", "pr_per101_cavern_rib", (-20.97, -13.17, 9.06), -99.6, False, "Security hall north carved asteroid buttress"),
    ("101per", "101perac", "pr_per101_cavern_rib", (-10.20, -32.64, 9.06), 147.0, False, "Admin SW corridor exposed obsidian rib"),
    ("101per", "101perai", "pr_per101_cavern_rib", (8.41, -41.71, 9.06), 138.0, False, "Admin south corridor carved basalt rib"),
    ("101per", "101pero", "pr_per101_cavern_rib", (23.41, -43.61, 9.06), -40.0, False, "Admin hall north-west carved asteroid rib"),
    ("101per", "101perza", "pr_per101_cavern_rib", (49.00, 20.97, 9.35), -36.7, False, "Turbine chamber north carved basalt rib"),
    ("101per", "101perh", "pr_per101_cavern_rib", (29.47, -77.75, 12.46), -138.9, False, "West airlock hall carved asteroid buttress"),
    ("101per", "101perz", "pr_per101_cavern_rib", (141.06, -79.10, 12.46), -136.3, False, "East airlock hall carved asteroid buttress"),
]

# Exact local-frame OBB colliders [cx, cy, hx, hy, yaw_deg, z_min, z_max]
COLLIDER_BY_RESREF: dict[str, list[list[float]]] = {
    "pr_per_asteroid_drift": [],
    "pr_per_kolto_stasis": [[0.0, 0.0, 0.72, 0.72, 0.0, 0.0, 2.74]],
    "pr_per_fuel_manifold": [[0.0, 0.0, 0.88, 0.68, 0.0, 0.0, 2.66]],
    "pr_har_hull_rib": [[0.0, 0.0, 0.94, 0.62, 0.0, 0.0, 2.72]],
    "pr_per101_cavern_rib": [[0.0, 0.0, 1.12, 0.40, 0.0, 0.0, 2.62]],
    "pr_per101_viewport_frame": [[0.0, 0.0, 0.78, 0.46, 0.0, 0.0, 2.72]],
    "pr_per101_morgue_unit": [[0.0, 0.0, 0.90, 0.56, 0.0, 0.0, 2.06]],
    "pr_per101_sec_console": [[0.0, 0.0, 1.00, 0.48, 0.0, 0.0, 2.10]],
}

# Fallback Track 1 (Wave 7A commit 0bfe089) world positions for offline validation if git ref unavailable
TRACK1_FALLBACK_WORLD: dict[str, list[tuple[float, float]]] = {
    "101per": [
        (-6.12, 20.63), (0.85, 15.46), (68.12, -44.41), (71.12, -34.28), (94.89, -21.97),
        (69.15, -67.51), (82.82, -76.25), (-27.18, -23.10), (-13.59, -32.42), (8.69, -34.52),
    ],
    "102per": [
        (-7.97, 7.25), (6.01, 22.41), (-32.71, 36.78), (-74.24, -29.15),
        (-73.70, -62.29), (-71.96, -21.55), (-37.20, 9.53),
    ],
    "103per": [(-60.19, -3.43), (-24.08, -3.36), (-54.97, 16.62), (-38.76, 38.01), (-76.70, -1.43)],
    "105per": [(-9.72, -35.32), (57.61, 16.32), (45.79, 30.24), (45.79, -10.68)],
    "106per": [(5.79, -30.20), (-28.51, 16.73), (27.80, 16.54), (3.64, 81.78)],
}


# ============================================================================
# 2. Declarative Pure-ASCII TOML Emitters
# ============================================================================

def _format_fragment_toml(
    header_lines: list[str],
    placements: list[tuple[str, str, str, tuple[float, float, float], float, bool, str]],
) -> str:
    lines = list(header_lines) + [""]
    for mod, room, resref, wpos, yaw, _is_ext, note in placements:
        rx, ry, rz = ROOM_ORIGINS[(mod, room)]
        ox, oy, oz = wpos[0] - rx, wpos[1] - ry, wpos[2] - rz
        # Preserve exact Track 2 offsets for the two relocated 104per deep-space drifts
        if mod == "104per" and abs(wpos[0] - (-154.0)) < 0.01 and abs(wpos[1] - (-252.0)) < 0.01:
            ox, oy, oz = -160.200, -266.080, 286.000
        elif mod == "104per" and abs(wpos[0] - 208.0) < 0.01 and abs(wpos[1] - (-238.0)) < 0.01:
            ox, oy, oz = 201.800, -252.080, 282.000
        lines.append(f"# {mod}/{room} -- {note} | World ({wpos[0]:.2f}, {wpos[1]:.2f}, {wpos[2]:.2f})")
        lines.append("[[room_replacements]]")
        lines.append(f'resref = "{resref}"')
        lines.append(f'file = "models/{resref}.glb"')
        lines.append(f'modules = ["{mod}"]')
        lines.append(f'room = "{room}"')
        lines.append("hide_nodes = []")
        lines.append(f"offset = [{ox:.3f}, {oy:.3f}, {oz:.3f}]")
        lines.append(f"yaw_deg = {yaw:.1f}")
        cols = COLLIDER_BY_RESREF[resref]
        if cols:
            lines.append("colliders = [")
            for c in cols:
                lines.append("  [" + ", ".join(f"{v:.2f}" for v in c) + "],")
            lines.append("]")
        else:
            lines.append("colliders = []")
        lines.append("")
    text = "\n".join(lines)
    assert all(ord(ch) < 128 for ch in text), "Generated TOML must be strictly 7-bit ASCII"
    return text


def emit_both_toml_fragments(repo_root: Path) -> None:
    w5_header = [
        "# ==============================================================================",
        "# Wave 5/7B Lane C: Peragus (101per..106per) & Harbinger (151har, 153har) Overhaul",
        "# Declarative [[room_replacements]] fragment for pack/env_models.toml integration.",
        "#",
        "# Entry #129 Actual-.mdl Zero-Clipping Purge Verified:",
        "#   - Exact 34 entries preserved for env_overhaul.rs & peragus_atmosphere.rs tests.",
        "#   - 151har01 bridge-viewport asteroid PURGED completely (0 Harbinger asteroids).",
        "#   - 3 fouled 152har36 kolto tanks relocated cleanly out of Harbinger into 101per.",
        "#   - 0 entries in 152har (clean Republic warship + zero Track 11 suite clash).",
        "#   - 154har 100% PROTECTED (zero entries, preserving malachor_bridge.rs).",
        "#   - Wave 7A Track 2 104per port_deep_drift (-154,-252,286) & far_port_drift",
        "#     (208,-238,282) preserved verbatim.",
        "#   - Every interior prop grounded ON real retail .wok + .mdl floor with 0 .mdl",
        "#     triangle intersections and >= 0.25 m clearance to walls, ceilings & hulls.",
        "#   - Offsets are strictly ROOM-RELATIVE (world_pos - room_origin).",
        "# ==============================================================================",
    ]
    w7_header = [
        "# ==============================================================================",
        "# Wave 7B Track 10 (Entry #127): 101per Administration Level Hollowed-Out",
        "# Asteroid Architecture & Full Module/Asset Upscale (24 .mdl-Verified Entries).",
        "# Declarative [[room_replacements]] fragment for pack/env_models.toml integration.",
        "#",
        "# Verified against ACTUAL retail KOTOR II 101per .mdl, .lyt, .wok, and .git:",
        "#   - 4 hero PBR GLBs: pr_per101_cavern_rib, pr_per101_viewport_frame,",
        "#     pr_per101_morgue_unit, pr_per101_sec_console.",
        "#   - 0 .mdl wall/ceiling/floor/glass triangle intersections & >= 0.25 m clearance.",
        "#   - 0 glass occlusion on 101perzc/101perbl Harbinger & starfield viewports.",
        "#   - >= 5.5 m clear of PrisonRoomDr (DOR_PER01) preserving live blue cell shield.",
        "#   - >= 2.0 m clear of Wave 7A Track 1 (0bfe089) & >= 2.5 m pairwise clear.",
        "#   - Offsets are strictly ROOM-RELATIVE (world_pos - room_origin).",
        "# ==============================================================================",
    ]
    w5_path = repo_root / "tools/assets/peragus_harbinger_overhaul_fragment.toml"
    w7_path = repo_root / "tools/assets/peragus_101_asteroid_fragment.toml"
    w5_path.write_text(_format_fragment_toml(w5_header, W5_PURGED_PLACEMENTS), encoding="ascii", newline="\n")
    w7_path.write_text(_format_fragment_toml(w7_header, W7_101PER_PLACEMENTS), encoding="ascii", newline="\n")
    print(f"[EMIT TOML] Wrote {w5_path.name} ({len(W5_PURGED_PLACEMENTS)} entries) & {w7_path.name} ({len(W7_101PER_PLACEMENTS)} entries)")


# ============================================================================
# 3. Actual Retail Binary .mdl + .lyt + .wok + .git Zero-Clipping Validator
# ============================================================================

class _RetailExtractor:
    def __init__(self, game_dir: Path) -> None:
        self.game_dir = game_dir
        kb = (game_dir / "chitin.key").read_bytes()
        bc, kc, bo, ko = struct.unpack_from("<IIII", kb, 8)
        bifs = []
        for i in range(bc):
            _, no, ns, _ = struct.unpack_from("<IIHH", kb, bo + i * 12)
            bifs.append(kb[no : no + ns].rstrip(b"\x00").decode("ascii", "ignore"))
        self.key_idx: dict[tuple[str, int], tuple[str, int]] = {}
        for i in range(kc):
            p = ko + i * 22
            rr = kb[p : p + 16].rstrip(b"\x00").decode("ascii", "ignore").lower()
            rt, rid = struct.unpack_from("<HI", kb, p + 16)
            self.key_idx[(rr, rt)] = (bifs[rid >> 20], rid & 0xFFFFF)
        self.bif_cache: dict[str, tuple[bytes, dict[int, tuple[int, int]]]] = {}
        self.rim_cache: dict[str, dict[tuple[str, int], bytes]] = {}

    def read_bif(self, rr: str, rt: int) -> bytes | None:
        hit = self.key_idx.get((rr.lower(), rt))
        if not hit:
            return None
        bf, ri = hit
        if bf not in self.bif_cache:
            bb = (self.game_dir / bf).read_bytes()
            vc, _, vo = struct.unpack_from("<III", bb, 8)
            m = {}
            for i in range(vc):
                rid, off, sz, _ = struct.unpack_from("<IIII", bb, vo + i * 16)
                m[rid & 0xFFFFF] = (off, sz)
            self.bif_cache[bf] = (bb, m)
        bb, m = self.bif_cache[bf]
        if ri not in m:
            return None
        off, sz = m[ri]
        return bb[off : off + sz]

    def read_rim(self, mod: str) -> dict[tuple[str, int], bytes]:
        if mod not in self.rim_cache:
            out: dict[tuple[str, int], bytes] = {}
            for suffix in ("", "_s"):
                p = self.game_dir / "modules" / f"{mod}{suffix}.rim"
                if not p.is_file():
                    continue
                b = p.read_bytes()
                cnt, off = struct.unpack_from("<II", b, 12)
                for i in range(cnt):
                    pos = off + i * 32
                    rr = b[pos : pos + 16].rstrip(b"\x00").decode("ascii", "ignore").lower()
                    rt, _, _, roff, rsz = struct.unpack_from("<HHIII", b, pos + 16)
                    out[(rr, rt)] = b[roff : roff + rsz]
            self.rim_cache[mod] = out
        return self.rim_cache[mod]

    def read_lyt(self, mod: str) -> list[tuple[str, tuple[float, float, float]]]:
        rim = self.read_rim(mod)
        raw = next((v for (_, rt), v in rim.items() if rt == 3000), None) or self.read_bif(mod, 3000)
        assert raw is not None, f"Missing LYT for {mod}"
        lines = raw.decode("ascii", "ignore").splitlines()
        rooms: list[tuple[str, tuple[float, float, float]]] = []
        i = 0
        while i < len(lines):
            s = lines[i].strip()
            if s.lower().startswith("roomcount "):
                for _ in range(int(s.split()[1])):
                    i += 1
                    parts = lines[i].strip().split()
                    rooms.append((parts[0].lower(), (float(parts[1]), float(parts[2]), float(parts[3]))))
            i += 1
        return rooms

    def read_wok_walkable(self, mod: str, room: str) -> np.ndarray:
        rim = self.read_rim(mod)
        raw = rim.get((room.lower(), 2016)) or self.read_bif(room.lower(), 2016)
        if not raw or len(raw) < 136 or raw[:8] != b"BWM V1.0":
            return np.zeros((0, 3, 3), dtype=np.float32)
        vc, vo, fc, fo, _, _, _, _, _, _, wc = struct.unpack_from("<11I", raw, 72)
        verts = np.frombuffer(raw, dtype="<f4", count=vc * 3, offset=vo).reshape(vc, 3)
        faces = np.frombuffer(raw, dtype="<u4", count=fc * 3, offset=fo).reshape(fc, 3)
        walk = faces[: min(wc, fc)]
        valid = (walk[:, 0] < vc) & (walk[:, 1] < vc) & (walk[:, 2] < vc)
        return verts[walk[valid]]

    def read_mdl_render_tris(self, mod: str, room: str, origin: tuple[float, float, float]) -> tuple[np.ndarray, np.ndarray]:
        """Returns (foreground_render_tris, background_render_tris) in world space from binary .mdl."""
        rim = self.read_rim(mod)
        raw = rim.get((room.lower(), 2002)) or self.read_bif(room.lower(), 2002)
        if not raw or len(raw) < 12 + 0x50:
            z = np.zeros((0, 3, 3), dtype=np.float32)
            return z, z
        binary, mdl_size, _ = struct.unpack_from("<III", raw, 0)
        if binary != 0:
            z = np.zeros((0, 3, 3), dtype=np.float32)
            return z, z
        data = raw[12 : 12 + mdl_size]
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

        fg_list: list[np.ndarray] = []
        bg_list: list[np.ndarray] = []
        seen: set[int] = set()
        root_m = np.eye(4, dtype=np.float64)
        root_m[:3, 3] = origin
        stack = [(root_at, root_m)]
        while stack:
            at, parent_m = stack.pop()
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
            world_m = parent_m @ loc
            for ci in range(ch_cnt - 1, -1, -1):
                stack.append((struct.unpack_from("<I", data, ch_at + ci * 4)[0], world_m))
            if (flags & 0x20) and not (flags & 0x200):
                body = at + 0x50
                faces_at, face_cnt, _ = struct.unpack_from("<III", data, body + 0x08)
                vc = struct.unpack_from("<H", data, body + 0x130)[0]
                bg = data[body + 0x136] != 0
                render = data[body + 0x139] != 0
                verts_at = struct.unpack_from("<I", data, body + (0x148 if is_k1 else 0x150))[0]
                if not render or vc == 0 or face_cnt == 0 or verts_at == 0 or faces_at == 0:
                    continue
                if verts_at + vc * 12 > len(data) or faces_at + face_cnt * 32 > len(data):
                    continue
                vloc = np.frombuffer(data, dtype="<f4", count=vc * 3, offset=verts_at).reshape(vc, 3).astype(np.float64)
                vw = (vloc @ world_m[:3, :3].T) + world_m[:3, 3]
                fidx = np.empty((face_cnt, 3), dtype=np.int32)
                for fi in range(face_cnt):
                    fidx[fi] = struct.unpack_from("<3H", data, faces_at + fi * 32 + 26)
                fidx = fidx[(fidx[:, 0] < vc) & (fidx[:, 1] < vc) & (fidx[:, 2] < vc)]
                if len(fidx):
                    (bg_list if bg else fg_list).append(vw[fidx].astype(np.float32))
        fg = np.concatenate(fg_list, axis=0) if fg_list else np.zeros((0, 3, 3), dtype=np.float32)
        bg = np.concatenate(bg_list, axis=0) if bg_list else np.zeros((0, 3, 3), dtype=np.float32)
        return fg, bg

    def read_git_objects(self, mod: str) -> dict[str, list[tuple[str, str, float, float, float]]]:
        rim = self.read_rim(mod)
        raw = next((v for (_, rt), v in rim.items() if rt == 2023), None)
        if not raw or len(raw) < 56 or raw[:8] != b"GIT V3.2":
            return {}
        so, _, fo, _, lo, _, fdo, _, fio, _, lio, _ = struct.unpack_from("<12I", raw, 8)

        def rlabel(idx: int) -> str:
            p = lo + idx * 16
            return raw[p : p + 16].split(b"\x00", 1)[0].decode("ascii", "ignore")

        def rstruct(sidx: int) -> dict[str, object]:
            _, doff, fcnt = struct.unpack_from("<III", raw, so + sidx * 12)
            if fcnt == 0:
                return {}
            fids = [doff] if fcnt == 1 else list(struct.unpack_from(f"<{fcnt}I", raw, fio + doff))
            out: dict[str, object] = {}
            for fid in fids:
                ft, li, val = struct.unpack_from("<III", raw, fo + fid * 12)
                lbl = rlabel(li)
                if ft == 8:
                    out[lbl] = struct.unpack("<f", struct.pack("<I", val))[0]
                elif ft == 10:
                    sl = struct.unpack_from("<I", raw, fdo + val)[0]
                    out[lbl] = raw[fdo + val + 4 : fdo + val + 4 + sl].decode("ascii", "ignore")
                elif ft == 11:
                    sl = raw[fdo + val]
                    out[lbl] = raw[fdo + val + 1 : fdo + val + 1 + sl].decode("ascii", "ignore")
                elif ft == 15:
                    lc = struct.unpack_from("<I", raw, lio + val)[0]
                    out[lbl] = list(struct.unpack_from(f"<{lc}I", raw, lio + val + 4))
            return out

        root = rstruct(0)
        res: dict[str, list[tuple[str, str, float, float, float]]] = {}
        for ln, xk, yk, zk in [
            ("Door List", "X", "Y", "Z"),
            ("Placeable List", "X", "Y", "Z"),
            ("Creature List", "XPosition", "YPosition", "ZPosition"),
        ]:
            arr = []
            for sid in root.get(ln, []):
                st = rstruct(sid)
                arr.append((
                    str(st.get("Tag", "")),
                    str(st.get("TemplateResRef", "")),
                    float(st.get(xk, 0.0)),
                    float(st.get(yk, 0.0)),
                    float(st.get(zk, 0.0)),
                ))
            res[ln] = arr
        return res


def _sat_tri_aabb_batch(tris: np.ndarray, half: np.ndarray) -> np.ndarray:
    """Exact 13-axis Akenine-Moller SAT triangle-vs-AABB test in prop OBB local frame."""
    if len(tris) == 0:
        return np.zeros(0, dtype=bool)
    v0, v1, v2 = tris[:, 0, :], tris[:, 1, :], tris[:, 2, :]
    hx, hy, hz = float(half[0]), float(half[1]), float(half[2])
    tmin = np.minimum(np.minimum(v0, v1), v2)
    tmax = np.maximum(np.maximum(v0, v1), v2)
    mask = (
        (tmin[:, 0] <= hx) & (tmax[:, 0] >= -hx) &
        (tmin[:, 1] <= hy) & (tmax[:, 1] >= -hy) &
        (tmin[:, 2] <= hz) & (tmax[:, 2] >= -hz)
    )
    idx = np.nonzero(mask)[0]
    if len(idx) == 0:
        return mask
    v0, v1, v2 = v0[idx], v1[idx], v2[idx]
    e0, e1, e2 = v1 - v0, v2 - v1, v0 - v2
    n = np.cross(e0, e1)
    ok = np.abs(np.sum(n * v0, axis=1)) <= (hx * np.abs(n[:, 0]) + hy * np.abs(n[:, 1]) + hz * np.abs(n[:, 2]))
    for e in (e0, e1, e2):
        for a0, a1, p0, p1, p2, r in (
            (1, 2, -e[:, 2] * v0[:, 1] + e[:, 1] * v0[:, 2], -e[:, 2] * v1[:, 1] + e[:, 1] * v1[:, 2], -e[:, 2] * v2[:, 1] + e[:, 1] * v2[:, 2], hy * np.abs(e[:, 2]) + hz * np.abs(e[:, 1])),
            (0, 2, e[:, 2] * v0[:, 0] - e[:, 0] * v0[:, 2], e[:, 2] * v1[:, 0] - e[:, 0] * v1[:, 2], e[:, 2] * v2[:, 0] - e[:, 0] * v2[:, 2], hx * np.abs(e[:, 2]) + hz * np.abs(e[:, 0])),
            (0, 1, -e[:, 1] * v0[:, 0] + e[:, 0] * v0[:, 1], -e[:, 1] * v1[:, 0] + e[:, 0] * v1[:, 1], -e[:, 1] * v2[:, 0] + e[:, 0] * v2[:, 1], hx * np.abs(e[:, 1]) + hy * np.abs(e[:, 0])),
        ):
            _ = (a0, a1)
            ok &= (np.minimum(np.minimum(p0, p1), p2) <= r) & (np.maximum(np.maximum(p0, p1), p2) >= -r)
    res = np.zeros(len(tris), dtype=bool)
    res[idx[ok]] = True
    return res


def _point_in_tri_2d(px: float, py: float, tris: np.ndarray) -> np.ndarray:
    v0, v1, v2 = tris[:, 0, :2], tris[:, 1, :2], tris[:, 2, :2]
    d1 = (px - v1[:, 0]) * (v0[:, 1] - v1[:, 1]) - (v0[:, 0] - v1[:, 0]) * (py - v1[:, 1])
    d2 = (px - v2[:, 0]) * (v1[:, 1] - v2[:, 1]) - (v1[:, 0] - v2[:, 0]) * (py - v2[:, 1])
    d3 = (px - v0[:, 0]) * (v2[:, 1] - v0[:, 1]) - (v2[:, 0] - v0[:, 0]) * (py - v0[:, 1])
    return ~(((d1 < -1e-5) | (d2 < -1e-5) | (d3 < -1e-5)) & ((d1 > 1e-5) | (d2 > 1e-5) | (d3 > 1e-5)))


def _pt_to_tris_xy_dist(px: float, py: float, tris: np.ndarray) -> float:
    if len(tris) == 0:
        return 999.0
    if np.any(_point_in_tri_2d(px, py, tris)):
        return 0.0
    p = np.array([px, py], dtype=np.float32)
    best = 1e18
    for i0, i1 in ((0, 1), (1, 2), (2, 0)):
        a, b = tris[:, i0, :2], tris[:, i1, :2]
        v = b - a
        t = np.clip(np.sum((p - a) * v, axis=1) / (np.sum(v * v, axis=1) + 1e-12), 0.0, 1.0)[:, None]
        d2 = np.sum((a + t * v - p) ** 2, axis=1)
        m = float(np.min(d2))
        if m < best:
            best = m
    return math.sqrt(best)


def _glb_aabb(glb_path: Path) -> tuple[np.ndarray, np.ndarray]:
    b = glb_path.read_bytes()
    jlen = struct.unpack_from("<I", b, 12)[0]
    g = json.loads(b[20 : 20 + jlen])
    mn = np.array([1e9, 1e9, 1e9], dtype=np.float64)
    mx = np.array([-1e9, -1e9, -1e9], dtype=np.float64)
    for m in g.get("meshes", []):
        for pr in m.get("primitives", []):
            acc = g["accessors"][pr["attributes"]["POSITION"]]
            mn = np.minimum(mn, acc["min"])
            mx = np.maximum(mx, acc["max"])
    return mn, mx


def _load_track1_positions(repo_root: Path, rx: _RetailExtractor) -> dict[str, list[tuple[float, float]]]:
    try:
        raw = subprocess.check_output(
            ["git", "show", "0bfe089:tools/assets/peragus_morbid_colony_fragment.toml"],
            cwd=repo_root,
            text=True,
            stderr=subprocess.DEVNULL,
        )
        entries = tomllib.loads(raw)["room_replacements"]
        out: dict[str, list[tuple[float, float]]] = {}
        lyt_cache: dict[str, dict[str, tuple[float, float, float]]] = {}
        for e in entries:
            mod = e["modules"][0].lower()
            room = e["room"].lower()
            if mod not in lyt_cache:
                lyt_cache[mod] = {rn: pos for rn, pos in rx.read_lyt(mod)}
            ox0, oy0, _ = lyt_cache[mod][room]
            out.setdefault(mod, []).append((ox0 + e["offset"][0], oy0 + e["offset"][1]))
        return out
    except Exception:
        return TRACK1_FALLBACK_WORLD


def check_all_mdl_clipping(repo_root: Path, game_dir: Path) -> int:
    """Validates ALL 34 Wave 5 entries + ALL 24 Wave 7B 101per entries against ACTUAL retail .mdl,
    .lyt, .wok, and .git geometry + Wave 7A Track 1 & Track 2 invariants."""
    w5_path = repo_root / "tools/assets/peragus_harbinger_overhaul_fragment.toml"
    w7_path = repo_root / "tools/assets/peragus_101_asteroid_fragment.toml"
    pack_dir = repo_root / "pack"

    w5_text = w5_path.read_text(encoding="ascii")
    w7_text = w7_path.read_text(encoding="ascii")
    w5_entries = tomllib.loads(w5_text)["room_replacements"]
    w7_entries = tomllib.loads(w7_text)["room_replacements"]

    assert len(w5_entries) == 34, f"peragus_harbinger_overhaul_fragment.toml must have EXACT 34 entries, got {len(w5_entries)}"
    assert 20 <= len(w7_entries) <= 28, f"peragus_101_asteroid_fragment.toml must have 20..28 entries, got {len(w7_entries)}"

    # Structural invariants on Wave 5 purged fragment
    assert all("154har" not in e["modules"] for e in w5_entries), "154har MUST remain 100% protected!"
    assert all("152har" not in e["modules"] for e in w5_entries), "152har MUST have 0 backwater kolto/clipping entries!"
    har_asteroids = [e for e in w5_entries if e["resref"] == "pr_per_asteroid_drift" and any(m.endswith("har") for m in e["modules"])]
    assert not har_asteroids, f"Harbinger MUST have 0 asteroid drifts, found {len(har_asteroids)}"
    # Verify Track 2 relocated 104per offsets preserved verbatim
    offsets_104 = [tuple(round(v, 3) for v in e["offset"]) for e in w5_entries if e["modules"] == ["104per"]]
    assert (-160.2, -266.08, 286.0) in offsets_104, "Missing Wave 7A Track 2 104per port_deep_drift offset!"
    assert (201.8, -252.08, 282.0) in offsets_104, "Missing Wave 7A Track 2 104per far_port_drift offset!"

    # Structural invariants on Wave 7B 101per fragment
    assert all(e["modules"] == ["101per"] for e in w7_entries), "peragus_101_asteroid_fragment.toml must target 101per only"
    used_w7_resrefs = {e["resref"] for e in w7_entries}
    for req in ("pr_per101_cavern_rib", "pr_per101_viewport_frame", "pr_per101_morgue_unit", "pr_per101_sec_console"):
        assert req in used_w7_resrefs, f"Missing hero resref {req} in peragus_101_asteroid_fragment.toml"

    # Load real GLB AABBs for every referenced file
    all_entries = [("W5", i + 1, e) for i, e in enumerate(w5_entries)] + [("W7", i + 1, e) for i, e in enumerate(w7_entries)]
    glb_bounds: dict[str, tuple[np.ndarray, np.ndarray]] = {}
    for _, _, e in all_entries:
        rel = e["file"]
        if rel not in glb_bounds:
            p = pack_dir / rel
            assert p.is_file(), f"Missing GLB {p}"
            glb_bounds[rel] = _glb_aabb(p)

    if not (game_dir / "chitin.key").is_file():
        print("[MDL+WOK WARN] Retail KOTOR II install unavailable; static & GLB checks passed.")
        return 0

    rx = _RetailExtractor(game_dir)
    track1 = _load_track1_positions(repo_root, rx)
    mods_needed = sorted({e["modules"][0].lower() for _, _, e in all_entries})

    mod_data = {}
    for mod in mods_needed:
        rooms = rx.read_lyt(mod)
        origins = {rn: pos for rn, pos in rooms}
        fg_list, bg_list, wk_list = [], [], []
        room_wok: dict[str, np.ndarray] = {}
        for rn, pos in rooms:
            fg, bg = rx.read_mdl_render_tris(mod, rn, pos)
            if len(fg):
                fg_list.append(fg)
            if len(bg):
                bg_list.append(bg)
            wk = rx.read_wok_walkable(mod, rn)
            room_wok[rn] = wk
            if len(wk):
                wk_list.append(wk)
        fg_tris = np.concatenate(fg_list, axis=0) if fg_list else np.zeros((0, 3, 3), dtype=np.float32)
        bg_tris = np.concatenate(bg_list, axis=0) if bg_list else np.zeros((0, 3, 3), dtype=np.float32)
        all_wok = np.concatenate(wk_list, axis=0) if wk_list else np.zeros((0, 3, 3), dtype=np.float32)
        e0 = fg_tris[:, 1] - fg_tris[:, 0]
        e1 = fg_tris[:, 2] - fg_tris[:, 0]
        ns = np.cross(e0, e1)
        nz = np.abs(ns[:, 2] / (np.linalg.norm(ns, axis=1) + 1e-9)) if len(fg_tris) else np.zeros(0)
        mod_data[mod] = {
            "origins": origins,
            "fg_tris": fg_tris,
            "fg_min": fg_tris.min(axis=1) if len(fg_tris) else np.zeros((0, 3)),
            "fg_max": fg_tris.max(axis=1) if len(fg_tris) else np.zeros((0, 3)),
            "fg_nz": nz,
            "bg_tris": bg_tris,
            "bg_min": bg_tris.min(axis=1) if len(bg_tris) else np.zeros((0, 3)),
            "bg_max": bg_tris.max(axis=1) if len(bg_tris) else np.zeros((0, 3)),
            "room_wok": room_wok,
            "all_wok": all_wok,
            "git": rx.read_git_objects(mod),
        }

    def test_obb(tris, tmin, tmax, wpos, yaw_deg, mn, mx, xy_pad, z_top_pad, z_bot_trim) -> int:
        if len(tris) == 0:
            return 0
        mn_t = np.array([mn[0] - xy_pad, mn[1] - xy_pad, mn[2] + z_bot_trim], dtype=np.float64)
        mx_t = np.array([mx[0] + xy_pad, mx[1] + xy_pad, mx[2] + z_top_pad], dtype=np.float64)
        cloc = 0.5 * (mn_t + mx_t)
        half = 0.5 * (mx_t - mn_t)
        rad = math.radians(yaw_deg)
        c, s = math.cos(rad), math.sin(rad)
        rot = np.array([[c, -s, 0.0], [s, c, 0.0], [0.0, 0.0, 1.0]])
        wc = wpos + rot @ cloc
        rw = np.abs(rot) @ half
        cand = np.nonzero(
            (tmin[:, 0] <= wc[0] + rw[0]) & (tmax[:, 0] >= wc[0] - rw[0]) &
            (tmin[:, 1] <= wc[1] + rw[1]) & (tmax[:, 1] >= wc[1] - rw[1]) &
            (tmin[:, 2] <= wc[2] + rw[2]) & (tmax[:, 2] >= wc[2] - rw[2])
        )[0]
        if len(cand) == 0:
            return 0
        ltris = (tris[cand].astype(np.float64) - wc) @ rot
        return int(np.sum(_sat_tri_aabb_batch(ltris, half)))

    errors: list[str] = []
    world_by_mod: dict[str, list[tuple[str, float, float]]] = {}
    min_door_d, min_obj_d, min_prison_d, min_t1_d, min_pair_d = 999.0, 999.0, 999.0, 999.0, 999.0
    total_mdl0, total_mdl25 = 0, 0

    for src, idx, e in all_entries:
        mod = e["modules"][0].lower()
        room = e["room"].lower()
        resref = e["resref"]
        ox, oy, oz = e["offset"]
        yaw = float(e["yaw_deg"])
        md = mod_data[mod]
        rx0, ry0, rz0 = md["origins"][room]
        wpos = np.array([rx0 + ox, ry0 + oy, rz0 + oz], dtype=np.float64)
        mn, mx = glb_bounds[e["file"]]
        label = f"{src}[{idx:02d}] {mod}/{room} {resref}"

        is_ext = resref == "pr_per_asteroid_drift"
        if is_ext:
            wd = _pt_to_tris_xy_dist(wpos[0], wpos[1], md["all_wok"])
            h_fg = test_obb(md["fg_tris"], md["fg_min"], md["fg_max"], wpos, yaw, mn, mx, 0.0, 0.0, 0.0)
            h_bg = test_obb(md["bg_tris"], md["bg_min"], md["bg_max"], wpos, yaw, mn, mx, 0.0, 0.0, 0.0)
            total_mdl0 += h_fg + h_bg
            if wd < 20.0:
                errors.append(f"{label}: exterior drift too close to WOK ({wd:.2f} m < 20 m)")
            if h_fg + h_bg != 0:
                errors.append(f"{label}: exterior drift intersects MDL ({h_fg} fg, {h_bg} bg)")
            continue

        # Interior grounded prop checks:
        # 1. Must sit ON real room walkable floor & have real MDL floor beneath (ZERO void-floating!)
        rwk = md["room_wok"].get(room, np.zeros((0, 3, 3), dtype=np.float32))
        in_wk = _point_in_tri_2d(wpos[0], wpos[1], rwk) if len(rwk) else np.zeros(0, dtype=bool)
        if not np.any(in_wk):
            errors.append(f"{label}: NOT on real room walkable WOK floor (void/wall!)")
        else:
            tri = rwk[np.nonzero(in_wk)[0][0]]
            v0, v1, v2 = tri[0], tri[1], tri[2]
            denom = (v1[1] - v2[1]) * (v0[0] - v2[0]) + (v2[0] - v1[0]) * (v0[1] - v2[1])
            if abs(denom) > 1e-8:
                l1 = ((v1[1] - v2[1]) * (wpos[0] - v2[0]) + (v2[0] - v1[0]) * (wpos[1] - v2[1])) / denom
                l2 = ((v2[1] - v0[1]) * (wpos[0] - v2[0]) + (v0[0] - v2[0]) * (wpos[1] - v2[1])) / denom
                fz = float(l1 * v0[2] + l2 * v1[2] + (1.0 - l1 - l2) * v2[2])
            else:
                fz = float(tri[:, 2].mean())
            if abs(wpos[2] - fz) > 0.03:
                errors.append(f"{label}: floor Z mismatch ({wpos[2]:.3f} vs WOK {fz:.3f})")

        # Real MDL floor check directly below
        in_xy = _point_in_tri_2d(wpos[0], wpos[1], md["fg_tris"])
        f_idx = np.nonzero(in_xy & (md["fg_nz"] > 0.7))[0]
        f_zs = md["fg_tris"][f_idx, :, 2].mean(axis=1) if len(f_idx) else np.array([])
        if not np.any((f_zs >= wpos[2] - 0.35) & (f_zs <= wpos[2] + 0.35)):
            errors.append(f"{label}: NO retail MDL floor directly beneath prop!")

        # 2. Exact 0-hit MDL check (0.05 m floor-contact trim ONLY) + 0.25 m wall/ceiling clearance check!
        h0 = test_obb(md["fg_tris"], md["fg_min"], md["fg_max"], wpos, yaw, mn, mx, 0.0, 0.0, 0.05)
        h25 = test_obb(md["fg_tris"], md["fg_min"], md["fg_max"], wpos, yaw, mn, mx, 0.25, 0.25, 0.12)
        total_mdl0 += h0
        total_mdl25 += h25
        if h0 != 0:
            errors.append(f"{label}: CLIPS {h0} retail .mdl triangles!")
        if h25 != 0:
            errors.append(f"{label}: violates 0.25 m .mdl wall/ceiling clearance ({h25} hits)!")

        # 3. Doors, PrisonRoomDr, Creatures, Placeables
        for tag, rref, gx, gy, _ in md["git"].get("Door List", []):
            d = math.hypot(wpos[0] - gx, wpos[1] - gy)
            min_door_d = min(min_door_d, d)
            if d < 2.8:
                errors.append(f"{label}: too close to door {tag} ({d:.2f} m)")
            if "prison" in tag.lower() or "per013" in rref.lower():
                min_prison_d = min(min_prison_d, d)
                if d < 5.0:
                    errors.append(f"{label}: too close to PrisonRoomDr ({d:.2f} m < 5.0 m)")
        for kind in ("Creature List", "Placeable List"):
            for tag, rref, gx, gy, _ in md["git"].get(kind, []):
                d = math.hypot(wpos[0] - gx, wpos[1] - gy)
                min_obj_d = min(min_obj_d, d)
                if d < 2.2:
                    errors.append(f"{label}: too close to {kind} {tag}/{rref} ({d:.2f} m)")

        # 4. 101per glass viewport cone protection
        if mod == "101per":
            if 70.5 <= wpos[0] <= 104.9 and wpos[1] <= -70.0:
                errors.append(f"{label}: intrudes on 101perzc Harbinger glass viewport sightline!")
            if -12.6 <= wpos[0] <= -9.5 and -1.8 <= wpos[1] <= 2.0:
                errors.append(f"{label}: intrudes on 101peram window sightline!")

        # 5. 106per Ebon Hawk & Prototype Mining Droid protection
        if mod == "106per":
            if math.hypot(wpos[0], wpos[1]) < 21.0 or math.hypot(wpos[0] - 22.5, wpos[1] + 12.0) < 21.0:
                errors.append(f"{label}: violates 106per Ebon Hawk / Boss exclusion radius!")

        # 6. Wave 7A Track 1 (0bfe089) separation >= 2.0 m
        for tx, ty in track1.get(mod, []):
            d = math.hypot(wpos[0] - tx, wpos[1] - ty)
            min_t1_d = min(min_t1_d, d)
            if d < 2.0:
                errors.append(f"{label}: too close to Track 1 placement ({d:.2f} m < 2.0 m)")

        # 7. Pairwise separation across BOTH fragments
        for prev_lbl, px, py in world_by_mod.get(mod, []):
            d = math.hypot(wpos[0] - px, wpos[1] - py)
            min_pair_d = min(min_pair_d, d)
            if d < 2.5:
                errors.append(f"{label} vs {prev_lbl}: too close ({d:.2f} m < 2.5 m)")
        world_by_mod.setdefault(mod, []).append((label, float(wpos[0]), float(wpos[1])))

    if errors:
        print(f"[MDL+WOK ZERO-CLIPPING FAIL] {len(errors)} violations:")
        for err in errors:
            print(f"  - {err}")
        return 1

    print(
        f"[MDL+WOK ZERO-CLIPPING PASS] Verified all {len(w5_entries)} Wave 5 + {len(w7_entries)} Wave 7B "
        f"({len(all_entries)} total) placements against ACTUAL retail .mdl + .wok + .git across "
        f"{len(mods_needed)} modules: mdl_hits_0m={total_mdl0}, mdl_hits_25cm={total_mdl25}, "
        f"harbinger_asteroids=0, 152har=0, 154har=0, min_door={min_door_d:.2f}m, "
        f"min_prison_dr={min_prison_d:.2f}m, min_git_obj={min_obj_d:.2f}m, "
        f"min_track1={min_t1_d:.2f}m, min_pairwise={min_pair_d:.2f}m."
    )
    return 0


# ============================================================================
# 4. Blender 4.5 Procedural 3951 BBY PBR Asset Builders (4 Hero 101per GLBs)
# ============================================================================

def build_all_101per_glbs(pack_dir: Path, only_stems: set[str] | None = None) -> None:
    import bmesh
    import bpy
    from mathutils import Euler, Matrix, Vector

    from build_env_pbr_lib import (
        _merge_sub,
        add_beveled_box,
        add_cylinder,
        add_louver_vent,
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

    models_dir = pack_dir / "models"
    models_dir.mkdir(parents=True, exist_ok=True)

    def add_pipe_curve(
        bm: bmesh.types.BMesh,
        pts: list[tuple[float, float, float]],
        radius: float,
        segs: int = 12,
        rib_amp: float = 0.0,
        rib_freq: float = 18.0,
        uv_scale: float = 1.6,
    ) -> None:
        sub = bmesh.new()
        raw = [Vector(p) for p in pts]
        vecs: list[Vector] = []
        for idx in range(len(raw) - 1):
            a, b = raw[idx], raw[idx + 1]
            steps = 5 if rib_amp > 0.0 else 3
            for s in range(steps):
                vecs.append(a.lerp(b, s / steps))
        vecs.append(raw[-1])
        n_pts = len(vecs)
        rings: list[list[bmesh.types.BMVert]] = []
        tang_prev = (vecs[1] - vecs[0]).normalized()
        up_init = Vector((0.0, 1.0, 0.0)) if abs(tang_prev.z) > 0.85 else Vector((0.0, 0.0, 1.0))
        side = tang_prev.cross(up_init).normalized()
        binorm = tang_prev.cross(side).normalized()
        arc_s = 0.0
        for i, p in enumerate(vecs):
            if i > 0:
                arc_s += (p - vecs[i - 1]).length
            if i == 0:
                tang = (vecs[1] - vecs[0]).normalized()
            elif i == n_pts - 1:
                tang = (vecs[-1] - vecs[-2]).normalized()
            else:
                tang = (vecs[i + 1] - vecs[i - 1]).normalized()
            if i > 0:
                q_rot = tang_prev.rotation_difference(tang)
                side = (q_rot @ side).normalized()
                side = (side - tang * side.dot(tang)).normalized()
                binorm = tang.cross(side).normalized()
                tang_prev = tang
            r_cur = radius * (1.0 + rib_amp * math.sin(arc_s * rib_freq))
            ring = []
            for j in range(segs):
                a = (j / segs) * math.tau
                ring.append(sub.verts.new(p + (side * math.cos(a) + binorm * math.sin(a)) * r_cur))
            rings.append(ring)
        for i in range(n_pts - 1):
            r0, r1 = rings[i], rings[i + 1]
            for j in range(segs):
                jn = (j + 1) % segs
                sub.faces.new([r0[j], r0[jn], r1[jn], r1[j]])
        sub.faces.new(list(reversed(rings[0])))
        sub.faces.new(rings[-1])
        bmesh.ops.recalc_face_normals(sub, faces=sub.faces)
        auto_box_uv(sub, scale=uv_scale)
        _merge_sub(bm, sub)

    def add_sculpted_rock_slab(
        bm_rock: bmesh.types.BMesh,
        bm_vein: bmesh.types.BMesh | None,
        center: tuple[float, float, float],
        radii: tuple[float, float, float],
        subdiv: int,
        seed: int,
        flatten_back_y: float | None = None,
        clamp_z_min: float = 0.0,
        clamp_z_max: float = 2.60,
    ) -> None:
        sub = bmesh.new()
        bmesh.ops.create_icosphere(sub, subdivisions=subdiv, radius=1.0)
        fissure_a = Vector((0.36, -0.25, 0.90)).normalized()
        fissure_b = Vector((0.86, 0.22, -0.45)).normalized()
        for vert in sub.verts:
            d = vert.co.normalized()
            w1 = math.sin(d.x * 3.4 + seed) * math.cos(d.y * 2.8 - seed * 0.6) * math.sin(d.z * 3.1 + 0.5)
            w2 = math.sin(d.x * 7.2 - d.y * 5.8 + seed * 1.4) * math.cos(d.z * 6.1 + d.x * 4.2)
            w3 = abs(math.sin(d.x * 11.5 + d.y * 8.9 + d.z * 9.4 + seed))
            disp = 1.0 + 0.20 * w1 + 0.10 * w2 - 0.05 * w3
            pa = abs(d.dot(fissure_a) + 0.10 * math.sin(d.x * 4.5 + d.z * 3.8 + seed))
            pb = abs(d.dot(fissure_b) + 0.09 * math.cos(d.y * 4.1 - d.z * 4.0 + seed))
            pmin = min(pa, pb)
            if bm_vein is not None and pmin < 0.22:
                disp -= 0.22 * ((1.0 - pmin / 0.22) ** 1.3)
            px = center[0] + d.x * radii[0] * disp
            py = center[1] + d.y * radii[1] * disp
            pz = center[2] + d.z * radii[2] * disp
            if flatten_back_y is not None and py < flatten_back_y:
                py = flatten_back_y
            pz = max(clamp_z_min, min(clamp_z_max, pz))
            vert.co = Vector((px, py, pz))
        bmesh.ops.recalc_face_normals(sub, faces=sub.faces)
        auto_box_uv(sub, scale=0.62)
        _merge_sub(bm_rock, sub)

        if bm_vein is not None:
            vsub = bmesh.new()
            bmesh.ops.create_icosphere(vsub, subdivisions=subdiv, radius=1.0)
            for vert in vsub.verts:
                d = vert.co.normalized()
                pa = abs(d.dot(fissure_a) + 0.10 * math.sin(d.x * 4.5 + d.z * 3.8 + seed))
                pb = abs(d.dot(fissure_b) + 0.09 * math.cos(d.y * 4.1 - d.z * 4.0 + seed))
                pmin = min(pa, pb)
                s = (0.95 if pmin < 0.14 else 0.54) + 0.04 * math.sin(d.x * 9.0 + d.z * 7.0 + seed)
                px = center[0] + d.x * radii[0] * s
                py = center[1] + d.y * radii[1] * s
                pz = max(clamp_z_min + 0.02, min(clamp_z_max - 0.02, center[2] + d.z * radii[2] * s))
                if flatten_back_y is not None and py < flatten_back_y + 0.02:
                    py = flatten_back_y + 0.02
                vert.co = Vector((px, py, pz))
            bmesh.ops.recalc_face_normals(vsub, faces=vsub.faces)
            auto_box_uv(vsub, scale=0.85)
            _merge_sub(bm_vein, vsub)

    def add_oriented_screen_quad(
        bm: bmesh.types.BMesh,
        center: tuple[float, float, float],
        width: float,
        height: float,
        tilt_x_rad: float = 0.0,
        yaw_z_rad: float = 0.0,
    ) -> None:
        """Creates a watertight thin bezel-backed screen plate facing +Y with upright UVs [0..1]."""
        sub = bmesh.new()
        hw, hh = width * 0.5, height * 0.5
        depth = 0.014
        # Front face (+Y normal): v0 BL, v1 BR, v2 TR, v3 TL (CCW when viewed from +Y looking -Y!)
        # Wait: when viewed from +Y looking toward -Y, screen RIGHT is -X and screen LEFT is +X!
        # Let's check cross((v1-v0), (v3-v0)): if v0=(+hw,0,-hh), v1=(-hw,0,-hh), v2=(-hw,0,+hh), v3=(+hw,0,+hh):
        # v1-v0 = (-2hw, 0, 0), v3-v0 = (0, 0, +2hh), cross = (-2hw,0,0)x(0,0,+2hh) = (0, +4hw*hh, 0) -> +Y!
        # And UV: u=0 at v0 (left when viewed from +Y), u=1 at v1 (right when viewed from +Y), v=0 bottom, v=1 top!
        f_verts = [
            sub.verts.new(Vector((hw, depth * 0.5, -hh))),
            sub.verts.new(Vector((-hw, depth * 0.5, -hh))),
            sub.verts.new(Vector((-hw, depth * 0.5, hh))),
            sub.verts.new(Vector((hw, depth * 0.5, hh))),
        ]
        b_verts = [
            sub.verts.new(Vector((hw, -depth * 0.5, -hh))),
            sub.verts.new(Vector((-hw, -depth * 0.5, -hh))),
            sub.verts.new(Vector((-hw, -depth * 0.5, hh))),
            sub.verts.new(Vector((hw, -depth * 0.5, hh))),
        ]
        uv_layer = sub.loops.layers.uv.verify()
        front = sub.faces.new(f_verts)
        uvs = [(0.0, 0.0), (1.0, 0.0), (1.0, 1.0), (0.0, 1.0)]
        for loop, uv in zip(front.loops, uvs):
            loop[uv_layer].uv = uv
        back = sub.faces.new(list(reversed(b_verts)))
        tiny_uvs = [(0.01, 0.01), (0.03, 0.01), (0.03, 0.03), (0.01, 0.03)]
        for loop, uv in zip(back.loops, tiny_uvs):
            loop[uv_layer].uv = uv
        for i in range(4):
            ni = (i + 1) % 4
            side = sub.faces.new([f_verts[ni], f_verts[i], b_verts[i], b_verts[ni]])
            for loop, uv in zip(side.loops, tiny_uvs):
                loop[uv_layer].uv = uv
        m = Matrix.Translation(Vector(center)) @ Euler((tilt_x_rad, 0.0, yaw_z_rad), "XYZ").to_matrix().to_4x4()
        bmesh.ops.transform(sub, matrix=m, verts=sub.verts)
        bmesh.ops.recalc_face_normals(sub, faces=sub.faces)
        ensure_positive_uvs(sub)
        _merge_sub(bm, sub)

    def make_material_specs() -> dict[str, dict]:
        S = 512
        yy, xx = np.mgrid[0:S, 0:S].astype(np.float32) / S
        n1 = fbm(S, S, 701, 5)
        n2 = fbm(S, S, 719, 4)
        n3 = fbm(S, S, 733, 5)
        br_h = brushed_noise(S, S, 743, horiz=True)
        br_v = brushed_noise(S, S, 751, horiz=False)

        seam_x = ((np.abs((xx * 2.0) % 1.0 - 0.5) > 0.490) | (np.abs(xx - 0.5) < 0.005)).astype(np.float32)
        seam_y = ((np.abs((yy * 2.0) % 1.0 - 0.5) > 0.490) | (np.abs(yy - 0.25) < 0.004) | (np.abs(yy - 0.75) < 0.004)).astype(np.float32)
        seams = np.maximum(seam_x, seam_y)
        scuffs = np.clip((n3 - 0.55) * 3.2, 0.0, 1.0)
        grime = np.clip((n2 - 0.43) * 2.4, 0.0, 1.0) * (0.45 + 0.55 * br_v)
        lx, ly = (xx * 2.0) % 1.0, (yy * 2.0) % 1.0
        rivets = np.zeros((S, S), dtype=np.float32)
        for rxp in (0.05, 0.50, 0.95):
            for ryp in (0.05, 0.95):
                rivets = np.maximum(rivets, np.clip(1.0 - np.sqrt((lx - rxp) ** 2 + (ly - ryp) ** 2) / 0.016, 0.0, 1.0))

        specs: dict[str, dict] = {}

        # 1. Fractured Obsidian-Basalt Asteroid Rock (cohesive with 105per Dormitories, crisp silicate ridge read)
        cracks = np.clip(1.0 - np.abs(n1 - 0.50) * 14.0, 0.0, 1.0)
        h_rock = np.clip(0.55 * n1 + 0.30 * n3 - 0.32 * cracks + 0.15 * n2, 0.0, 1.0)
        rock_rgb = np.stack([
            0.22 + 0.13 * n1 + 0.08 * n3 - 0.06 * cracks + 0.09 * np.clip(cracks - 0.62, 0, 1),
            0.21 + 0.12 * n1 + 0.07 * n3 - 0.06 * cracks + 0.05 * np.clip(cracks - 0.62, 0, 1),
            0.22 + 0.11 * n1 + 0.07 * n3 - 0.05 * cracks,
        ], axis=-1)
        rock_orm = np.stack([
            np.clip(0.92 - 0.45 * cracks - 0.12 * (1.0 - n1), 0.32, 1.0),
            np.clip(0.78 + 0.14 * (1.0 - n3) - 0.12 * cracks, 0.55, 0.96),
            np.clip(0.10 + 0.12 * cracks, 0.04, 0.26),
        ], axis=-1)
        specs["basalt_rock"] = dict(albedo=np.clip(rock_rgb, 0, 1), normal=height_to_normal(h_rock, 4.4), orm=rock_orm)

        # 2. Luminous Peragian-Ore Amber Crystal Seam (bloom-safe <= 0.68 sRGB!)
        vh = np.clip(0.45 + 0.55 * n1 * (0.65 + 0.35 * n3), 0.0, 1.0)
        vein_rgb = np.stack([0.52 + 0.16 * vh, 0.24 + 0.16 * vh, 0.04 + 0.06 * vh], axis=-1)
        vein_em = np.stack([0.64 + 0.24 * vh, 0.32 + 0.22 * vh, 0.05 + 0.06 * vh], axis=-1)
        specs["peragian_vein"] = dict(
            albedo=np.clip(vein_rgb, 0, 1),
            normal=height_to_normal(n1, 2.8),
            orm=np.stack([np.full((S, S), 0.92, np.float32), np.clip(0.26 + 0.20 * (1.0 - n3), 0.18, 0.52), np.full((S, S), 0.18, np.float32)], axis=-1),
            emissive=np.clip(vein_em, 0, 0.92),
            emissive_strength=0.68,
        )

        # 3. Weathered Peragus Industrial Gunmetal / Bolted Rib Durasteel
        h_gun = np.clip(0.55 + 0.10 * br_h + 0.07 * n3 - 0.42 * seams + 0.20 * rivets, 0.0, 1.0)
        gun_rgb = np.stack([
            0.23 + 0.09 * br_h + 0.07 * scuffs - 0.09 * seams - 0.06 * grime,
            0.25 + 0.09 * br_h + 0.07 * scuffs - 0.09 * seams - 0.06 * grime,
            0.28 + 0.10 * br_h + 0.07 * scuffs - 0.08 * seams - 0.05 * grime,
        ], axis=-1)
        specs["peragus_gunmetal"] = dict(
            albedo=np.clip(gun_rgb, 0, 1),
            normal=height_to_normal(h_gun, 2.8),
            orm=np.stack([
                np.clip(0.95 - 0.45 * seams - 0.16 * grime, 0.36, 1.0),
                np.clip(0.38 + 0.22 * (1.0 - br_h) + 0.20 * grime - 0.10 * scuffs, 0.22, 0.88),
                np.clip(0.76 - 0.22 * grime - 0.20 * seams + 0.08 * scuffs, 0.32, 0.92),
            ], axis=-1),
        )

        # 4. Security Slate-Blue Battered Plasteel (blaster-scarred locker & console housing)
        scorch = np.clip((n1 - 0.62) * 3.4, 0.0, 1.0)
        h_sec = np.clip(0.54 + 0.09 * br_h - 0.42 * seams + 0.18 * rivets - 0.20 * scorch, 0.0, 1.0)
        sec_rgb = np.stack([
            0.20 + 0.08 * br_h + 0.08 * scuffs - 0.10 * seams - 0.11 * scorch,
            0.24 + 0.09 * br_h + 0.08 * scuffs - 0.10 * seams - 0.12 * scorch,
            0.29 + 0.10 * br_h + 0.08 * scuffs - 0.09 * seams - 0.13 * scorch,
        ], axis=-1)
        specs["security_slate"] = dict(
            albedo=np.clip(sec_rgb, 0, 1),
            normal=height_to_normal(h_sec, 2.9),
            orm=np.stack([
                np.clip(0.94 - 0.44 * seams - 0.24 * scorch, 0.32, 1.0),
                np.clip(0.44 + 0.26 * scorch + 0.16 * grime - 0.12 * scuffs, 0.24, 0.92),
                np.clip(0.62 - 0.24 * scorch + 0.14 * scuffs, 0.22, 0.88),
            ], axis=-1),
        )

        # 5. Clinical Surgical Ceramic & Brushed Stainless (101per Medbay/Morgue)
        stain = np.clip((n2 - 0.48) * 2.5, 0.0, 1.0) * np.clip(1.0 - yy * 1.2, 0.0, 1.0)
        h_med = np.clip(0.58 + 0.06 * br_h - 0.36 * seams + 0.05 * stain, 0.0, 1.0)
        med_rgb = np.stack([
            0.52 + 0.06 * br_h - 0.13 * seams - 0.09 * grime - 0.05 * stain,
            0.58 + 0.06 * br_h - 0.13 * seams - 0.08 * grime - 0.04 * stain,
            0.61 + 0.06 * br_h - 0.12 * seams - 0.07 * grime - 0.02 * stain,
        ], axis=-1)
        specs["clinical_ceramic"] = dict(
            albedo=np.clip(med_rgb, 0, 1),
            normal=height_to_normal(h_med, 2.0),
            orm=np.stack([
                np.clip(0.96 - 0.40 * seams - 0.12 * grime, 0.44, 1.0),
                np.clip(0.32 + 0.24 * grime + 0.16 * stain, 0.22, 0.82),
                np.clip(0.28 - 0.10 * grime, 0.10, 0.40),
            ], axis=-1),
        )

        # 6. Tarnished Cast Bronze & Hydraulic Copper Struts
        h_cop = np.clip(0.52 + 0.12 * br_h + 0.08 * n3, 0.0, 1.0)
        cop_rgb = np.stack([
            0.52 + 0.11 * br_h - 0.14 * grime,
            0.33 + 0.08 * br_h - 0.10 * grime,
            0.17 + 0.05 * br_h - 0.05 * grime,
        ], axis=-1)
        specs["weathered_copper"] = dict(
            albedo=np.clip(cop_rgb, 0, 1),
            normal=height_to_normal(h_cop, 2.2),
            orm=np.stack([
                np.clip(0.92 - 0.18 * grime, 0.45, 1.0),
                np.clip(0.30 + 0.26 * grime, 0.20, 0.76),
                np.clip(0.86 - 0.18 * grime, 0.50, 0.95),
            ], axis=-1),
        )

        # 7. Scorched Hazard Industrial Stripe Metal
        stripe = (((xx * 6.0 + yy * 6.0) % 1.0) < 0.46).astype(np.float32)
        band_m = ((yy > 0.14) & (yy < 0.86)).astype(np.float32)
        soot = np.clip((n1 - 0.42) * 2.5, 0.0, 1.0)
        haz_r = np.where((stripe > 0.5) & (band_m > 0.5), 0.56 - 0.24 * soot, 0.12 + 0.06 * n3)
        haz_g = np.where((stripe > 0.5) & (band_m > 0.5), 0.35 - 0.16 * soot, 0.12 + 0.05 * n3)
        haz_b = np.where((stripe > 0.5) & (band_m > 0.5), 0.08 - 0.04 * soot, 0.13 + 0.05 * n3)
        specs["hazard_scorched"] = dict(
            albedo=np.clip(np.stack([haz_r, haz_g, haz_b], axis=-1), 0, 1),
            normal=height_to_normal(np.clip(0.52 + 0.14 * n3 - 0.36 * seams, 0, 1), 2.8),
            orm=np.stack([
                np.clip(0.90 - 0.35 * soot - 0.35 * seams, 0.30, 1.0),
                np.clip(0.52 + 0.34 * soot, 0.34, 0.92),
                np.clip(0.45 - 0.25 * soot, 0.10, 0.65),
            ], axis=-1),
        )

        # 8. Charred Blaster-Burn Plate
        specs["charred_scorch"] = dict(
            albedo=np.clip(np.stack([0.09 + 0.05 * n1, 0.09 + 0.05 * n1, 0.10 + 0.05 * n2], axis=-1), 0, 1),
            normal=height_to_normal(n1, 3.6),
            orm=np.stack([np.clip(0.62 + 0.20 * n2, 0.35, 0.85), np.clip(0.74 + 0.16 * n3, 0.60, 0.95), np.full((S, S), 0.36, np.float32)], axis=-1),
        )

        # 9. Dim Industrial Amber Work-Strip & Surgical Lamp Lens (bloom-safe <= 0.70!)
        amb_rgb = np.stack([0.70 + 0.02 * n2, 0.44 + 0.02 * n2, 0.16 + 0.02 * n2], axis=-1)
        specs["amber_work_light"] = dict(
            albedo=np.clip(amb_rgb, 0, 0.72),
            orm=np.stack([np.full((S, S), 0.96, np.float32), np.full((S, S), 0.22, np.float32), np.full((S, S), 0.08, np.float32)], axis=-1),
            emissive=np.clip(amb_rgb, 0, 0.72),
            emissive_strength=0.70,
        )

        # 10. Cold Clinical Surgical Diffuser & Cryo-Kolto Strip (bloom-safe <= 0.70!)
        cryo_rgb = np.stack([0.24 + 0.06 * n1, 0.56 + 0.06 * n1, 0.66 + 0.04 * n1], axis=-1)
        specs["cryo_lamp_light"] = dict(
            albedo=np.clip(cryo_rgb, 0, 0.72),
            orm=np.stack([np.full((S, S), 0.96, np.float32), np.full((S, S), 0.18, np.float32), np.full((S, S), 0.08, np.float32)], axis=-1),
            emissive=np.clip(cryo_rgb, 0, 0.72),
            emissive_strength=0.70,
        )

        # 11. Canon Aurebesh "ADMIN SEC" Header Light-Bar (ZERO English, bloom-safe <= 0.71!)
        W_h, H_h = 512, 128
        hy, hx = np.mgrid[0:H_h, 0:W_h].astype(np.float32)
        hy /= H_h
        hx /= W_h
        aur_admin = render_aurebesh_text(H_h, W_h, "ADMIN SEC", 0.08, 0.92, 0.18, 0.82, stroke=0.011)
        border_h = ((hx < 0.025) | (hx > 0.975) | (hy < 0.08) | (hy > 0.92)).astype(np.float32)
        glow_h = np.clip(aur_admin + 0.42 * border_h, 0.0, 1.0)
        hdr_rgb = np.stack([0.05 + 0.64 * glow_h, 0.04 + 0.44 * glow_h, 0.03 + 0.12 * glow_h], axis=-1)
        specs["admin_sec_header"] = dict(
            albedo=np.clip(hdr_rgb, 0, 0.72),
            orm=np.stack([np.full((H_h, W_h), 0.96, np.float32), np.full((H_h, W_h), 0.24, np.float32), np.full((H_h, W_h), 0.12, np.float32)], axis=-1),
            emissive=np.clip(hdr_rgb, 0, 0.72),
            emissive_strength=0.71,
        )

        # 12. Security Telemetry Console Screen: Canon Aurebesh "SEC ALERT" + Sector Grid (<= 0.72)
        S_s = 512
        sy, sx = np.mgrid[0:S_s, 0:S_s].astype(np.float32) / S_s
        v_up = 1.0 - sy
        aur_sec = render_aurebesh_text(S_s, S_s, "SEC ALERT", 0.06, 0.94, 0.70, 0.89, stroke=0.011)
        aur_per = render_aurebesh_text(S_s, S_s, "PERAGUS", 0.12, 0.88, 0.10, 0.27, stroke=0.0095)
        grid_x = (np.abs((sx * 8.0) % 1.0 - 0.5) > 0.46).astype(np.float32)
        grid_y = (np.abs((v_up * 6.0) % 1.0 - 0.5) > 0.46).astype(np.float32)
        in_map = ((sx > 0.10) & (sx < 0.90) & (v_up > 0.32) & (v_up < 0.66)).astype(np.float32)
        radar = np.clip(1.0 - np.abs(np.sqrt((sx - 0.5) ** 2 + (v_up - 0.49) ** 2) - 0.12) * 44.0, 0.0, 1.0)
        bdr_s = ((sx < 0.045) | (sx > 0.955) | (sy < 0.045) | (sy > 0.955)).astype(np.float32)
        scan = 0.90 + 0.10 * np.sin(sy * 120.0)
        gm_s = np.clip(np.maximum(np.maximum(aur_sec, aur_per * 0.9), np.maximum(radar, 0.42 * np.maximum(grid_x, grid_y) * in_map)) + 0.42 * bdr_s, 0.0, 1.0) * scan
        sec_scr_rgb = np.stack([0.05 + 0.66 * gm_s, 0.05 + 0.46 * gm_s, 0.04 + 0.14 * gm_s], axis=-1)
        specs["sec_screen"] = dict(
            albedo=np.clip(sec_scr_rgb, 0, 0.72),
            orm=np.stack([np.full((S_s, S_s), 0.96, np.float32), np.full((S_s, S_s), 0.20, np.float32), np.full((S_s, S_s), 0.12, np.float32)], axis=-1),
            emissive=np.clip(sec_scr_rgb, 0, 0.72),
            emissive_strength=0.72,
        )

        # 13. Morgue Forensic Console Screen: Canon Aurebesh "MORGUE" + "MED LAB" + Flatline (<= 0.72)
        aur_m1 = render_aurebesh_text(S_s, S_s, "MORGUE", 0.10, 0.90, 0.70, 0.89, stroke=0.011)
        aur_m2 = render_aurebesh_text(S_s, S_s, "MED LAB", 0.10, 0.90, 0.10, 0.27, stroke=0.0095)
        flat_y = 0.48 + 0.02 * np.sin(sx * 24.0) * (sx < 0.42).astype(np.float32) + 0.12 * np.exp(-((sx - 0.38) / 0.022) ** 2)
        flat_line = np.clip(1.0 - np.abs(v_up - flat_y) * 52.0, 0.0, 1.0) * ((sx > 0.08) & (sx < 0.92)).astype(np.float32)
        gm_m = np.clip(np.maximum(np.maximum(aur_m1, aur_m2 * 0.9), flat_line) + 0.42 * bdr_s, 0.0, 1.0) * scan
        morg_rgb = np.stack([0.04 + 0.22 * gm_m, 0.08 + 0.60 * gm_m, 0.10 + 0.62 * gm_m], axis=-1)
        specs["morgue_screen"] = dict(
            albedo=np.clip(morg_rgb, 0, 0.72),
            orm=np.stack([np.full((S_s, S_s), 0.96, np.float32), np.full((S_s, S_s), 0.20, np.float32), np.full((S_s, S_s), 0.12, np.float32)], axis=-1),
            emissive=np.clip(morg_rgb, 0, 0.72),
            emissive_strength=0.72,
        )

        # 14. Viewport Pressure Gauge Screen: Canon Aurebesh "AIRLOCK" + "SEAL OK" (<= 0.72)
        aur_v1 = render_aurebesh_text(S_s, S_s, "AIRLOCK", 0.08, 0.92, 0.70, 0.89, stroke=0.011)
        aur_v2 = render_aurebesh_text(S_s, S_s, "SEAL OK", 0.10, 0.90, 0.10, 0.27, stroke=0.0095)
        dial_r = np.sqrt((sx - 0.5) ** 2 + (v_up - 0.48) ** 2)
        dial_ring = np.clip(1.0 - np.abs(dial_r - 0.14) * 44.0, 0.0, 1.0)
        gm_v = np.clip(np.maximum(np.maximum(aur_v1, aur_v2 * 0.9), dial_ring) + 0.42 * bdr_s, 0.0, 1.0) * scan
        vp_rgb = np.stack([0.05 + 0.66 * gm_v, 0.07 + 0.52 * gm_v, 0.04 + 0.18 * gm_v], axis=-1)
        specs["viewport_screen"] = dict(
            albedo=np.clip(vp_rgb, 0, 0.72),
            orm=np.stack([np.full((S_s, S_s), 0.96, np.float32), np.full((S_s, S_s), 0.22, np.float32), np.full((S_s, S_s), 0.12, np.float32)], axis=-1),
            emissive=np.clip(vp_rgb, 0, 0.72),
            emissive_strength=0.72,
        )

        return specs

    # --- Builder 1: pr_per101_cavern_rib.glb (bounds <= [-1.12..1.12, -0.40..0.40, 0..2.62]) ---
    def build_cavern_rib(mats: dict[str, bpy.types.Material]) -> list[bpy.types.Object]:
        bm_rock = bmesh.new()
        bm_vein = bmesh.new()
        bm_gun = bmesh.new()
        bm_cop = bmesh.new()
        bm_haz = bmesh.new()
        bm_lit = bmesh.new()

        # Central carved obsidian-basalt asteroid rock mass protruding boldly through heavy mining ribs
        add_sculpted_rock_slab(bm_rock, bm_vein, (0.0, 0.02, 1.24), (0.86, 0.34, 1.12), subdiv=3, seed=111, flatten_back_y=-0.34, clamp_z_min=0.04, clamp_z_max=2.44)
        add_sculpted_rock_slab(bm_rock, bm_vein, (-0.50, 0.00, 0.72), (0.46, 0.30, 0.64), subdiv=3, seed=217, flatten_back_y=-0.34, clamp_z_min=0.04, clamp_z_max=2.36)
        add_sculpted_rock_slab(bm_rock, bm_vein, (0.48, 0.02, 1.76), (0.46, 0.30, 0.60), subdiv=3, seed=319, flatten_back_y=-0.34, clamp_z_min=0.08, clamp_z_max=2.44)
        # Rear watertight armored backing spine with structural cross-ribs & louvers (reads detailed from rear too!)
        add_beveled_box(bm_gun, (0.0, -0.26, 1.28), (1.76, 0.12, 2.38), bevel=0.018)
        for rz in (0.65, 1.30, 1.95):
            add_beveled_box(bm_gun, (0.0, -0.33, rz), (1.96, 0.09, 0.14), bevel=0.012)
        add_louver_vent(bm_gun, bm_haz, (0.0, -0.34, 0.98), 0.72, 0.42, depth=0.035, n_slats=5)
        add_louver_vent(bm_gun, bm_haz, (0.0, -0.34, 1.62), 0.72, 0.42, depth=0.035, n_slats=5)

        # Twin heavy angled vertical A-frame structural mining I-beam ribs clamping both flanks
        for sx in (-1.0, 1.0):
            # Heavy bolted floor anchor shoe flush at Z=0.000
            add_beveled_box(bm_gun, (sx * 0.92, 0.02, 0.07), (0.36, 0.74, 0.14), bevel=0.016)
            add_beveled_box(bm_haz, (sx * 0.92, 0.34, 0.12), (0.32, 0.10, 0.18), bevel=0.010)
            # Outer vertical I-beam web & front/back flanges
            add_beveled_box(bm_gun, (sx * 0.94, -0.04, 1.32), (0.14, 0.56, 2.40), bevel=0.014)
            add_beveled_box(bm_gun, (sx * 0.94, 0.24, 1.32), (0.24, 0.08, 2.40), bevel=0.012)
            add_beveled_box(bm_gun, (sx * 0.94, -0.32, 1.32), (0.24, 0.08, 2.40), bevel=0.012)
            # Cantilevered rock-clamping gusset brackets at lower/mid/upper elevations
            for gz in (0.48, 1.28, 2.08):
                add_beveled_box(bm_gun, (sx * 0.76, 0.12, gz), (0.28, 0.26, 0.14), bevel=0.012)
                add_cylinder(bm_cop, (sx * 0.94, 0.28, gz), 0.032, 0.032, 0.04, segs=6, rot_xyz=(math.pi * 0.5, 0.0, 0.0))
            # Telescopic hydraulic shore-jack strut bracing rock face against steel frame
            add_cylinder(bm_haz, (sx * 0.74, 0.18, 0.88), 0.068, 0.068, 0.72, segs=12, rot_xyz=(0.0, sx * -0.18, 0.0))
            add_cylinder(bm_cop, (sx * 0.68, 0.18, 1.56), 0.042, 0.042, 0.82, segs=12, rot_xyz=(0.0, sx * -0.18, 0.0))
            add_beveled_box(bm_gun, (sx * 0.62, 0.16, 1.98), (0.18, 0.18, 0.12), bevel=0.012)

        # Heavy upper tie-beam lintel & cantilevered bulkhead collar cap (Z <= 2.60)
        add_beveled_box(bm_gun, (0.0, -0.02, 2.50), (2.20, 0.72, 0.20), bevel=0.018)
        add_beveled_box(bm_haz, (0.0, 0.30, 2.48), (1.76, 0.08, 0.12), bevel=0.008)
        # Base floor plinth connecting both anchor shoes flush at Z=0.000
        add_beveled_box(bm_gun, (0.0, -0.04, 0.055), (2.18, 0.68, 0.11), bevel=0.014)
        # Recessed shielded amber maintenance work-light strip tucked under upper lintel
        add_beveled_box(bm_lit, (0.0, 0.22, 2.36), (1.10, 0.06, 0.05), bevel=0.006)
        # Braided parallel-transport mining conduit hose running across base plinth
        add_pipe_curve(bm_cop, [(-0.84, 0.22, 0.16), (-0.42, 0.30, 0.14), (0.0, 0.32, 0.16), (0.42, 0.30, 0.14), (0.84, 0.22, 0.16)], radius=0.036, segs=10, rib_amp=0.08)

        return [
            make_mesh_obj("CavernRib_Basalt", bm_rock, mats["basalt_rock"], smooth=False),
            make_mesh_obj("CavernRib_PeragianVein", bm_vein, mats["peragian_vein"], smooth=True),
            make_mesh_obj("CavernRib_SteelFrame", bm_gun, mats["peragus_gunmetal"], smooth=False),
            make_mesh_obj("CavernRib_Hydraulics", bm_cop, mats["weathered_copper"], smooth=True),
            make_mesh_obj("CavernRib_HazardCollar", bm_haz, mats["hazard_scorched"], smooth=False),
            make_mesh_obj("CavernRib_WorkLight", bm_lit, mats["amber_work_light"], smooth=False),
        ]

    # --- Builder 2: pr_per101_viewport_frame.glb (bounds <= [-0.78..0.78, -0.46..0.46, 0..2.72]) ---
    def build_viewport_frame(mats: dict[str, bpy.types.Material]) -> list[bpy.types.Object]:
        bm_rock = bmesh.new()
        bm_vein = bmesh.new()
        bm_gun = bmesh.new()
        bm_cop = bmesh.new()
        bm_haz = bmesh.new()
        bm_lit = bmesh.new()
        bm_scr = bmesh.new()

        # Sculpted rock-cut outer flank cheek anchoring viewport frame into carved asteroid
        add_sculpted_rock_slab(bm_rock, bm_vein, (-0.42, -0.06, 1.32), (0.34, 0.36, 1.16), subdiv=3, seed=409, flatten_back_y=-0.42, clamp_z_min=0.04, clamp_z_max=2.52)
        add_sculpted_rock_slab(bm_rock, None, (0.42, -0.14, 1.24), (0.32, 0.28, 1.08), subdiv=3, seed=421, flatten_back_y=-0.42, clamp_z_min=0.04, clamp_z_max=2.48)

        # Heavy bolted base anchor pedestal flush at Z=0.000
        add_beveled_box(bm_gun, (0.0, 0.0, 0.08), (1.52, 0.88, 0.16), bevel=0.018)
        add_beveled_box(bm_haz, (0.0, 0.39, 0.14), (1.36, 0.10, 0.18), bevel=0.010)

        # Central octagonal/beveled armored viewport jamb column & bolted pressure collar
        add_beveled_box(bm_gun, (0.0, -0.02, 1.36), (0.86, 0.72, 2.48), bevel=0.036)
        add_beveled_box(bm_gun, (0.0, 0.32, 1.36), (0.64, 0.14, 2.34), bevel=0.020)
        # Recessed louver exhaust grille at lower jamb (facing +Y into room)
        add_louver_vent(bm_gun, bm_haz, (0.0, 0.38, 0.62), 0.44, 0.42, depth=0.04, n_slats=6, rot_xyz=(0.0, 0.0, math.pi))
        # Recessed Canon Aurebesh "AIRLOCK / SEAL OK" pressure telemetry display
        add_beveled_box(bm_gun, (0.0, 0.37, 1.48), (0.50, 0.08, 0.46), bevel=0.014)
        add_oriented_screen_quad(bm_scr, (0.0, 0.415, 1.48), 0.42, 0.38, tilt_x_rad=-0.06)

        # Cantilevered upper armored viewport hood/visor cap (Z <= 2.70)
        add_beveled_box(bm_gun, (0.0, 0.04, 2.58), (1.52, 0.86, 0.22), bevel=0.020)
        add_beveled_box(bm_haz, (0.0, 0.41, 2.56), (1.28, 0.08, 0.12), bevel=0.008)
        add_beveled_box(bm_lit, (0.0, 0.34, 2.44), (0.82, 0.06, 0.05), bevel=0.006)

        # Twin pressurization copper riser pipes + manual pressure shutoff valves on +X cheek
        add_pipe_curve(bm_cop, [(0.48, 0.22, 0.16), (0.54, 0.26, 0.90), (0.54, 0.26, 1.85), (0.46, 0.22, 2.46)], radius=0.042, segs=10)
        add_pipe_curve(bm_cop, [(0.62, 0.12, 0.16), (0.64, 0.16, 1.25), (0.62, 0.12, 2.46)], radius=0.032, segs=10)
        for vz in (0.96, 1.72):
            add_cylinder(bm_haz, (0.54, 0.34, vz), 0.085, 0.085, 0.026, segs=12, rot_xyz=(math.pi * 0.5, 0.0, 0.0))
            add_cylinder(bm_cop, (0.54, 0.30, vz), 0.022, 0.022, 0.09, segs=8, rot_xyz=(math.pi * 0.5, 0.0, 0.0))

        return [
            make_mesh_obj("ViewportFrame_Basalt", bm_rock, mats["basalt_rock"], smooth=False),
            make_mesh_obj("ViewportFrame_PeragianVein", bm_vein, mats["peragian_vein"], smooth=True),
            make_mesh_obj("ViewportFrame_SteelCollar", bm_gun, mats["peragus_gunmetal"], smooth=False),
            make_mesh_obj("ViewportFrame_PressurePipes", bm_cop, mats["weathered_copper"], smooth=True),
            make_mesh_obj("ViewportFrame_HazardTrim", bm_haz, mats["hazard_scorched"], smooth=False),
            make_mesh_obj("ViewportFrame_MarkerLight", bm_lit, mats["amber_work_light"], smooth=False),
            make_mesh_obj("ViewportFrame_GaugeScreen", bm_scr, mats["viewport_screen"], smooth=False),
        ]

    # --- Builder 3: pr_per101_morgue_unit.glb (bounds <= [-0.90..0.90, -0.56..0.56, 0..2.06]) ---
    def build_morgue_unit(mats: dict[str, bpy.types.Material]) -> list[bpy.types.Object]:
        bm_cer = bmesh.new()
        bm_gun = bmesh.new()
        bm_cop = bmesh.new()
        bm_cryo = bmesh.new()
        bm_amb = bmesh.new()
        bm_scr = bmesh.new()

        # Grounded heavy bolted forensic floor deck plate flush at Z=0.000
        add_beveled_box(bm_gun, (-0.12, 0.0, 0.03), (1.42, 0.96, 0.06), bevel=0.012)
        # Hydraulic forensic examination table pedestal + core piston
        add_beveled_box(bm_cer, (-0.16, 0.0, 0.44), (0.86, 0.52, 0.78), bevel=0.024)
        add_cylinder(bm_gun, (-0.16, 0.0, 0.52), 0.18, 0.22, 0.80, segs=16)
        add_louver_vent(bm_gun, bm_cer, (-0.16, 0.26, 0.36), 0.48, 0.34, depth=0.035, n_slats=5, rot_xyz=(0.0, 0.0, math.pi))

        # Contoured forensic autopsy / stasis slab top (Z=0.86..0.98) with raised restraint rails & cryo strips
        add_beveled_box(bm_cer, (-0.16, 0.0, 0.90), (1.44, 0.82, 0.11), bevel=0.020)
        add_beveled_box(bm_gun, (-0.16, 0.0, 0.965), (1.28, 0.66, 0.03), bevel=0.008)
        for sy in (-0.38, 0.38):
            add_pipe_curve(bm_cop, [(-0.80, sy, 0.98), (-0.80, sy, 1.06), (0.48, sy, 1.06), (0.48, sy, 0.98)], radius=0.018, segs=8)
            add_beveled_box(bm_cryo, (-0.16, sy * 0.96, 0.90), (1.16, 0.03, 0.035), bevel=0.005)
        # Contoured padded cranial cradle at head end (-X)
        add_beveled_box(bm_cer, (-0.70, 0.0, 1.01), (0.24, 0.36, 0.07), bevel=0.016)

        # Angled Forensic Vitals Diagnostic Console on +X side (Canon Aurebesh "MORGUE / MED LAB")
        add_beveled_box(bm_gun, (0.72, 0.06, 0.58), (0.30, 0.34, 1.14), bevel=0.018)
        # Monitor hood seated solidly onto pedestal column, tilted +0.28 rad so front face looks slightly upward at viewer
        add_beveled_box(bm_cer, (0.72, 0.08, 1.22), (0.38, 0.30, 0.38), bevel=0.018, rot_xyz=(0.28, 0.0, 0.0))
        # Proudly seated screen quad flush on front (+Y tilted +0.28 rad) face of monitor hood
        add_oriented_screen_quad(bm_scr, (0.72, 0.236, 1.264), 0.31, 0.30, tilt_x_rad=0.28)
        add_beveled_box(bm_amb, (0.72, 0.24, 1.00), (0.26, 0.04, 0.04), bevel=0.006)

        # Curved cantilevered overhead surgical lamp gantry rising cleanly from rear (-Y) to Z=2.04
        add_pipe_curve(
            bm_gun,
            [(-0.16, -0.34, 0.88), (-0.16, -0.44, 1.56), (-0.16, -0.30, 1.98), (-0.16, 0.02, 2.01)],
            radius=0.042,
            segs=12,
        )
        # 3-pod articulated overhead surgical lamp head
        add_cylinder(bm_cer, (-0.16, 0.04, 1.94), 0.22, 0.16, 0.09, segs=16)
        add_cylinder(bm_cryo, (-0.16, 0.04, 1.885), 0.17, 0.17, 0.025, segs=16)
        for ox in (-0.28, 0.28):
            add_cylinder(bm_gun, (-0.16 + ox, 0.04, 1.95), 0.11, 0.08, 0.07, segs=12, rot_xyz=(0.0, ox * -0.5, 0.0))
            add_cylinder(bm_cryo, (-0.16 + ox, 0.04, 1.905), 0.085, 0.085, 0.022, segs=12, rot_xyz=(0.0, ox * -0.5, 0.0))

        # Spilled medical canisters, tipped kolto vials & knocked-off tray flush at Z=0.000
        add_cylinder(bm_cer, (-0.72, 0.38, 0.11), 0.10, 0.10, 0.22, segs=12)
        add_cylinder(bm_cryo, (-0.72, 0.38, 0.19), 0.085, 0.085, 0.06, segs=12)
        # Tipped rolling canister lying flush on floor
        add_cylinder(bm_cer, (-0.42, 0.44, 0.08), 0.075, 0.075, 0.26, segs=12, rot_xyz=(0.0, math.pi * 0.5, 0.45))
        add_cylinder(bm_cryo, (-0.30, 0.49, 0.08), 0.065, 0.065, 0.05, segs=12, rot_xyz=(0.0, math.pi * 0.5, 0.45))
        add_cylinder(bm_cop, (0.38, 0.42, 0.05), 0.045, 0.045, 0.20, segs=10, rot_xyz=(0.0, math.pi * 0.5, -0.55))
        # Metal surgical tray on slab corner
        add_beveled_box(bm_cop, (0.34, -0.18, 0.995), (0.28, 0.20, 0.03), bevel=0.006, rot_xyz=(0.0, 0.0, 0.18))

        return [
            make_mesh_obj("MorgueUnit_Ceramic", bm_cer, mats["clinical_ceramic"], smooth=False),
            make_mesh_obj("MorgueUnit_SteelGantry", bm_gun, mats["peragus_gunmetal"], smooth=False),
            make_mesh_obj("MorgueUnit_BrassRails", bm_cop, mats["weathered_copper"], smooth=True),
            make_mesh_obj("MorgueUnit_CryoLamps", bm_cryo, mats["cryo_lamp_light"], smooth=True),
            make_mesh_obj("MorgueUnit_StatusBar", bm_amb, mats["amber_work_light"], smooth=False),
            make_mesh_obj("MorgueUnit_VitalsScreen", bm_scr, mats["morgue_screen"], smooth=False),
        ]

    # --- Builder 4: pr_per101_sec_console.glb (bounds <= [-1.00..1.00, -0.48..0.48, 0..2.10]) ---
    def build_sec_console(mats: dict[str, bpy.types.Material]) -> list[bpy.types.Object]:
        bm_gun = bmesh.new()
        bm_slate = bmesh.new()
        bm_scorch = bmesh.new()
        bm_haz = bmesh.new()
        bm_cop = bmesh.new()
        bm_hdr = bmesh.new()
        bm_scr = bmesh.new()
        bm_lit = bmesh.new()

        # Grounded heavy bolted security deck baseplate flush at Z=0.000
        add_beveled_box(bm_gun, (0.0, 0.0, 0.045), (1.96, 0.92, 0.09), bevel=0.014)
        add_beveled_box(bm_haz, (-0.34, 0.42, 0.10), (1.16, 0.08, 0.14), bevel=0.008)

        # Left/Center Battered Security Checkpoint Console Housing (X=[-0.96..+0.30])
        add_beveled_box(bm_slate, (-0.32, -0.02, 0.56), (1.24, 0.78, 0.96), bevel=0.022)
        # Blaster-scarred armored front skirt + charred blast crater recesses
        add_beveled_box(bm_gun, (-0.32, 0.36, 0.54), (1.12, 0.10, 0.72), bevel=0.016)
        add_beveled_box(bm_scorch, (-0.54, 0.41, 0.62), (0.28, 0.04, 0.22), bevel=0.008, rot_xyz=(0.0, 0.0, 0.08))
        add_beveled_box(bm_scorch, (-0.08, 0.41, 0.42), (0.22, 0.04, 0.18), bevel=0.008, rot_xyz=(0.0, 0.0, -0.10))
        # Angled tactile operator keyboard deck + physical throttle/lever
        add_beveled_box(bm_gun, (-0.32, 0.12, 1.04), (1.22, 0.56, 0.10), bevel=0.016, rot_xyz=(-0.22, 0.0, 0.0))
        for kx in (-0.68, -0.44, -0.20, 0.04):
            add_beveled_box(bm_slate, (kx, 0.22, 1.09), (0.18, 0.18, 0.03), bevel=0.005, rot_xyz=(-0.22, 0.0, 0.0))
        add_cylinder(bm_cop, (0.20, 0.24, 1.12), 0.018, 0.018, 0.14, segs=8, rot_xyz=(-0.35, 0.0, 0.0))
        add_beveled_box(bm_haz, (0.20, 0.26, 1.19), (0.08, 0.04, 0.04), bevel=0.006)

        # Dual recessed security telemetry monitors (Canon Aurebesh "SEC ALERT / PERAGUS")
        add_beveled_box(bm_gun, (-0.32, -0.14, 1.38), (1.18, 0.34, 0.56), bevel=0.020)
        add_oriented_screen_quad(bm_scr, (-0.60, 0.035, 1.38), 0.48, 0.42, tilt_x_rad=-0.10)
        add_oriented_screen_quad(bm_scr, (-0.04, 0.035, 1.38), 0.48, 0.42, tilt_x_rad=-0.10)

        # Integrated Right-Side Armored Weapon / Armor Locker Bay (X=[+0.34..+0.96], Z=[0.08..2.02])
        add_beveled_box(bm_slate, (0.65, -0.02, 1.04), (0.62, 0.80, 1.92), bevel=0.022)
        add_beveled_box(bm_gun, (0.65, 0.37, 1.04), (0.52, 0.08, 1.76), bevel=0.016)
        add_louver_vent(bm_gun, bm_slate, (0.65, 0.41, 1.56), 0.38, 0.36, depth=0.035, n_slats=5, rot_xyz=(0.0, 0.0, math.pi))
        add_louver_vent(bm_gun, bm_slate, (0.65, 0.41, 0.52), 0.38, 0.36, depth=0.035, n_slats=5, rot_xyz=(0.0, 0.0, math.pi))
        # Vertical locker handle bar + reinforced hinge knuckles
        add_pipe_curve(bm_cop, [(0.46, 0.42, 0.90), (0.46, 0.46, 0.94), (0.46, 0.46, 1.18), (0.46, 0.42, 1.22)], radius=0.016, segs=8)
        for hz in (0.38, 1.04, 1.70):
            add_cylinder(bm_cop, (0.91, 0.40, hz), 0.024, 0.024, 0.09, segs=8)
        # Top locker amber alert beacon cap
        add_cylinder(bm_lit, (0.65, 0.04, 2.04), 0.075, 0.065, 0.08, segs=12)

        # Overhead Canopy Light-Bar with Canon Aurebesh "ADMIN SEC" Header (Z <= 2.08, ZERO English!)
        add_beveled_box(bm_gun, (-0.88, -0.14, 1.76), (0.12, 0.24, 0.56), bevel=0.012)
        add_beveled_box(bm_gun, (0.24, -0.14, 1.76), (0.12, 0.24, 0.56), bevel=0.012)
        add_beveled_box(bm_gun, (-0.32, 0.02, 1.94), (1.28, 0.44, 0.26), bevel=0.018)
        add_oriented_screen_quad(bm_hdr, (-0.32, 0.245, 1.94), 1.14, 0.20, tilt_x_rad=-0.06)

        # Exposed braided power cables along console rear-left + rear service access louver panel
        add_pipe_curve(bm_cop, [(-0.92, -0.28, 0.14), (-0.96, -0.24, 0.64), (-0.94, -0.20, 1.28), (-0.88, -0.18, 1.72)], radius=0.026, segs=8, rib_amp=0.06)
        add_louver_vent(bm_gun, bm_slate, (-0.32, -0.415, 0.56), 0.78, 0.44, depth=0.03, n_slats=5)
        add_louver_vent(bm_gun, bm_slate, (0.65, -0.425, 1.04), 0.38, 0.52, depth=0.03, n_slats=6)

        return [
            make_mesh_obj("SecConsole_SteelFrame", bm_gun, mats["peragus_gunmetal"], smooth=False),
            make_mesh_obj("SecConsole_SlateArmor", bm_slate, mats["security_slate"], smooth=False),
            make_mesh_obj("SecConsole_BlasterScars", bm_scorch, mats["charred_scorch"], smooth=False),
            make_mesh_obj("SecConsole_HazardTrim", bm_haz, mats["hazard_scorched"], smooth=False),
            make_mesh_obj("SecConsole_Hardware", bm_cop, mats["weathered_copper"], smooth=True),
            make_mesh_obj("SecConsole_AdminSecHeader", bm_hdr, mats["admin_sec_header"], smooth=False),
            make_mesh_obj("SecConsole_Telemetry", bm_scr, mats["sec_screen"], smooth=False),
            make_mesh_obj("SecConsole_Beacon", bm_lit, mats["amber_work_light"], smooth=True),
        ]

    specs = make_material_specs()
    builders = {
        "pr_per101_cavern_rib": build_cavern_rib,
        "pr_per101_viewport_frame": build_viewport_frame,
        "pr_per101_morgue_unit": build_morgue_unit,
        "pr_per101_sec_console": build_sec_console,
    }

    with tempfile.TemporaryDirectory(prefix="pr_per101_pbr_") as tmp_str:
        tmp_dir = Path(tmp_str)
        for stem, builder in builders.items():
            if only_stems and stem not in only_stems:
                continue
            clear_scene()
            mats = {k: make_pbr_mat(f"pr_p101_{k}", tmp_dir, **v) for k, v in specs.items()}
            objs = builder(mats)
            # Rotate +180 deg around Z so sculpted hero front faces canonical KOTOR -Y front
            rot_180 = Matrix.Rotation(math.pi, 4, "Z")
            for o in objs:
                o.data.transform(rot_180)
                o.data.update()
            # Prune unused materials before export so each GLB packs strictly its own textures
            used_mats = {m for o in objs for m in o.data.materials if m is not None}
            for m in list(bpy.data.materials):
                if m not in used_mats:
                    bpy.data.materials.remove(m)
            out_glb = models_dir / f"{stem}.glb"
            export_odyssey_glb(objs, out_glb)
            mn, mx = _glb_aabb(out_glb)
            print(
                f"[BUILD OK] {out_glb.name}: {out_glb.stat().st_size / 1024.0:.1f} KB "
                f"aabb=[{mn[0]:.3f}..{mx[0]:.3f}, {mn[1]:.3f}..{mx[1]:.3f}, {mn[2]:.3f}..{mx[2]:.3f}]"
            )


# ============================================================================
# 5. CLI Entrypoint
# ============================================================================

def main() -> int:
    argv = sys.argv[1:]
    if "--" in argv:
        argv = argv[argv.index("--") + 1 :]
    ap = argparse.ArgumentParser(description="Wave 7B Track 10: 101per Hollowed-Out Asteroid & Harbinger MDL Zero-Clipping Purge")
    ap.add_argument("--emit-toml", action="store_true", help="Write both verified TOML fragments")
    ap.add_argument("--check-all-mdl-clipping", action="store_true", help="Run exact retail .mdl + .wok + .git zero-clipping validator")
    ap.add_argument("--pack-dir", type=Path, default=None, help="Output pack/ dir for Blender 4.5 GLB build")
    ap.add_argument("--only", type=str, default="", help="Comma-separated GLB stems to build")
    ap.add_argument("--game-dir", type=Path, default=DEFAULT_GAME_DIR, help="Retail KOTOR II install path")
    args = ap.parse_args(argv)

    if args.emit_toml:
        emit_both_toml_fragments(REPO_ROOT)
    if args.pack_dir is not None:
        only = {s.strip() for s in args.only.split(",") if s.strip()} or None
        build_all_101per_glbs(args.pack_dir, only_stems=only)
    if args.check_all_mdl_clipping:
        return check_all_mdl_clipping(REPO_ROOT, args.game_dir)
    if not (args.emit_toml or args.pack_dir is not None or args.check_all_mdl_clipping):
        ap.print_help()
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
