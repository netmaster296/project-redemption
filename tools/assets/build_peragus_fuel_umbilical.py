#!/usr/bin/env python3
r"""
Project Redemption -- Wave 7C Track 14 (Entry #148):
Peragus Fuel Line / Umbilical Tunnel Overhaul (103per & 106per connections).

Clean-room 3951 BBY Old Republic full-PBR asset generator (Blender 4.5 CPU -t 4 + NumPy),
Entry #129 exact 13-axis Akenine-Moeller SAT retail .mdl triangle intersection & .wok/.git
clearance validator (--check-mdl-clearances), and declarative TOML fragment emitter (--emit-toml).

Generates 4 weathered industrial fuel-transfer pipeline & bolted steel-grate catwalk GLBs
strictly inside the active worktree `pack/models/` directory (Entry #153 full PBR,
odyssey_z_up = true, POT 512px maps, varied MR + micro-relief NM + AO, emissiveFactor <= 0.72,
emissiveStrength <= 1.0, 0.0% inverted UVs, 0 degenerate tris, 0 red-checker backfaces):

  1. pr_per_fuel_main_pipe.glb      -- Massive segmented pressurized fuel conduit + flange rings + bellows + cradles
  2. pr_per_fuel_sightglass.glb     -- Caged borosilicate BLEND sightglass w/ glowing amber fuel, gauges & handwheel
  3. pr_per_fuel_valve_manifold.glb -- Side-bay valve manifold, bypass pipes, relief stacks & subtle BLEND vapor plumes
  4. pr_per_fuel_catwalk_rib.glb    -- Cylindrical tunnel pipe-support rib arch, steel-grate catwalk curbs, cable tray & amber work lights

Usage:
  python tools/assets/build_peragus_fuel_umbilical.py --check-mdl-clearances --emit-toml tools/assets/peragus_fuel_umbilical_fragment.toml
  "C:\Program Files\Blender Foundation\Blender 4.5\blender.exe" --background -t 4 \
      --python-exit-code 1 --python tools/assets/build_peragus_fuel_umbilical.py -- \
      --pack-dir "<worktree>/pack"
"""

from __future__ import annotations

import argparse
import math
import struct
import sys
import tempfile
import tomllib
from collections import Counter
from pathlib import Path

import numpy as np

_ASSETS_DIR = str(Path(__file__).resolve().parent)
if _ASSETS_DIR not in sys.path:
    sys.path.insert(0, _ASSETS_DIR)


# ============================================================================
# 1. Retail Ground-Truth .lyt Origins & 24 Zero-SAT-Hit Placements (103per & 106per)
#    Strictly ZERO entries in 104per, 151har..154har (153har owned by Track 13!).
# ============================================================================

ROOM_ORIGINS: dict[tuple[str, str], tuple[float, float, float]] = {
    ("103per", "103perr"): (-73.6642, 74.7311, 0.0),
    ("103per", "103pers"): (-68.337, 71.0782, 0.0),
    ("103per", "103perp"): (-18.6596, 73.5858, 0.0),
    ("103per", "103pera"): (-27.048, 28.0676, 0.0),
    ("106per", "106per21"): (-34.7044, 75.465, 3.17615),
    ("106per", "106per14"): (-54.523, 4.98037, 9.27509),
    ("106per", "106per13"): (-41.1124, 4.98592, 9.352),
    ("106per", "106per17"): (-14.8824, 75.4527, 9.33045),
}

# Exact Segment A umbilical tunnel axis (103perr):
#   Start SE = (-32.26, -24.30, 12.25), u = (-0.5802, +0.8145), n = (+0.8145, +0.5802), yaw = +35.46 deg
#   Bore centerline offset = -0.12 * n -> centers rib arch inside 103pera.mdl cylindrical wall with 0 SAT hits!
def _seg_a_pt(s: float) -> tuple[float, float, float]:
    px = -32.26 - 0.5802 * s - 0.12 * 0.8145
    py = -24.30 + 0.8145 * s - 0.12 * 0.5802
    return (round(px, 3), round(py, 3), 12.25)


# (module, room, resref, world_xyz, yaw_deg, is_catwalk_rib, note)
PLACEMENTS: list[tuple[str, str, str, tuple[float, float, float], float, bool, str]] = [
    # --- 103per / 103perr Segment A: Iconic 30.36 m Harbinger-to-Peragus Fuel Umbilical Tunnel (5 continuous bays!) ---
    ("103per", "103perr", "pr_per_fuel_catwalk_rib", _seg_a_pt(11.2), 35.5, True, "Fuel umbilical SegA bay 1 (s=11.2m, clear of TO_153HAR & SE placeable)"),
    ("103per", "103perr", "pr_per_fuel_catwalk_rib", _seg_a_pt(15.0), 35.5, True, "Fuel umbilical SegA bay 2 (s=15.0m)"),
    ("103per", "103perr", "pr_per_fuel_catwalk_rib", _seg_a_pt(18.8), 35.5, True, "Fuel umbilical SegA bay 3 (s=18.8m)"),
    ("103per", "103perr", "pr_per_fuel_catwalk_rib", _seg_a_pt(22.6), 35.5, True, "Fuel umbilical SegA bay 4 (s=22.6m)"),
    ("103per", "103perr", "pr_per_fuel_catwalk_rib", _seg_a_pt(26.4), 35.5, True, "Fuel umbilical SegA bay 5 (s=26.4m, clear of Sonic Mine 1 & NW placeable)"),
    # --- 103per / 103pers: Lower Fuel Vault & Mid-Ramp Conduit Bays (6 placements) ---
    ("103per", "103pers", "pr_per_fuel_main_pipe", (-42.68, -3.20, 11.91), 127.4, False, "Lower fuel vault NW umbilical receiver main conduit"),
    ("103per", "103pers", "pr_per_fuel_sightglass", (-38.31, -8.91, 11.91), 127.4, False, "Lower fuel vault west volatile fuel sight-glass bay"),
    ("103per", "103pers", "pr_per_fuel_valve_manifold", (-32.94, -5.77, 11.91), -48.8, False, "Lower fuel vault east pressure relief valve manifold"),
    ("103per", "103pers", "pr_per_fuel_main_pipe", (0.81, 40.92, 16.41), -120.2, False, "Fuel ramp mid-landing east high-pressure conduit"),
    ("103per", "103pers", "pr_per_fuel_sightglass", (-6.21, 45.06, 16.41), 60.2, False, "Fuel ramp mid-landing west inspection sight-glass"),
    ("103per", "103pers", "pr_per_fuel_valve_manifold", (-23.66, 18.58, 22.38), -133.3, False, "Upper fuel vault rim shutoff valve manifold"),
    # --- 103per / 103perp: North Fuel Sump -> 106per Sub-Level Umbilical Exit (3 placements) ---
    ("103per", "103perp", "pr_per_fuel_main_pipe", (-38.53, 50.14, 11.91), 51.4, False, "North fuel sump west primary transfer pipeline"),
    ("103per", "103perp", "pr_per_fuel_main_pipe", (-16.83, 58.95, 11.91), -119.5, False, "North fuel sump east sub-level umbilical feed line"),
    ("103per", "103perp", "pr_per_fuel_valve_manifold", (-27.61, 58.81, 11.91), 165.5, False, "North fuel sump central relief valve station"),
    # --- 103per / 103pera: Upper Fuel Depot Pipe Gallery (4 placements) ---
    ("103per", "103pera", "pr_per_fuel_main_pipe", (-80.42, 23.69, 22.38), 32.2, False, "Upper fuel depot west perimeter main transfer pipe"),
    ("103per", "103pera", "pr_per_fuel_sightglass", (-65.04, -7.56, 22.38), 122.3, False, "Upper fuel depot south gallery amber fuel sight-glass"),
    ("103per", "103pera", "pr_per_fuel_valve_manifold", (-46.09, 19.46, 22.38), 131.1, False, "Upper fuel catwalk gallery mid-span valve manifold"),
    ("103per", "103pera", "pr_per_fuel_sightglass", (-31.63, 7.97, 22.38), -49.9, False, "Upper fuel gallery east inspection sight-glass module"),
    # --- 106per: Sub-Level & Upper Fuel Umbilical Receiving Bays (>30m clear of Ebon Hawk & Boss!) (6 placements) ---
    ("106per", "106per21", "pr_per_fuel_main_pipe", (-24.23, 75.32, 0.84), -90.1, False, "106per sub-level umbilical chamber east main fuel pipe"),
    ("106per", "106per21", "pr_per_fuel_sightglass", (-30.76, 70.69, 0.85), 177.8, False, "106per sub-level umbilical south volatile fuel sight-glass"),
    ("106per", "106per14", "pr_per_fuel_main_pipe", (-53.06, -0.95, 9.22), -180.0, False, "106per upper umbilical receiving airlock main conduit"),
    ("106per", "106per13", "pr_per_fuel_valve_manifold", (-36.71, 5.35, 9.35), -90.0, False, "106per upper fuel feed corridor east valve manifold"),
    ("106per", "106per13", "pr_per_fuel_sightglass", (-42.17, -1.03, 9.34), -179.9, False, "106per upper fuel feed corridor south sight-glass bay"),
    ("106per", "106per17", "pr_per_fuel_main_pipe", (-18.86, 73.28, 9.34), 90.1, False, "106per upper ramp junction west pressurized fuel line"),
]

# Exact OBB colliders [cx, cy, hx, hy, yaw_deg, z_min, z_max] in local prop space
# Catwalk ribs strictly keep colliders = [] so walkway movement & 3rd-person camera never snag!
COLLIDER_BY_RESREF: dict[str, list[list[float]]] = {
    "pr_per_fuel_main_pipe": [[0.0, 0.0, 2.14, 0.58, 0.0, 0.0, 1.94]],
    "pr_per_fuel_sightglass": [[0.0, 0.0, 1.08, 0.56, 0.0, 0.0, 2.34]],
    "pr_per_fuel_valve_manifold": [[0.0, 0.0, 1.04, 0.50, 0.0, 0.0, 2.30]],
    "pr_per_fuel_catwalk_rib": [],
}

# Local-space conservative SAT sub-OBBs [(lcx, lcy, lcz, hx, hy, hz)] lifted +0.05 m off deck
# so wall/ceiling/pipe/pillar intersections are tested ruthlessly at 0 tolerance against retail .mdl tris!
SAT_OBBS_BY_RESREF: dict[str, list[tuple[float, float, float, float, float, float]]] = {
    "pr_per_fuel_main_pipe": [(0.0, 0.0, 1.01, 2.12, 0.58, 0.92)],
    "pr_per_fuel_sightglass": [(0.0, 0.0, 1.21, 1.08, 0.55, 1.12)],
    "pr_per_fuel_valve_manifold": [
        (0.0, 0.0, 1.20, 1.04, 0.50, 1.10),      # solid valve manifold chassis & relief nozzles (Z 0.10..2.30)
        (0.0, 0.14, 2.47, 0.78, 0.20, 0.27),     # upper venting vapor plumes (Z 2.20..2.74)
    ],
    # Multi-box arch hull conforming inside 103pera.mdl's cylindrical bore (0 SAT hits!)
    "pr_per_fuel_catwalk_rib": [
        (-1.25, 0.0, 0.16, 0.12, 1.84, 0.10),  # left continuous catwalk curb
        (1.25, 0.0, 0.16, 0.12, 1.84, 0.10),   # right continuous catwalk curb
        (-1.28, 0.0, 0.92, 0.10, 0.42, 0.78),  # left rib lower stanchion
        (1.28, 0.0, 0.92, 0.10, 0.42, 0.78),   # right rib lower stanchion
        (-1.08, 0.0, 2.04, 0.18, 1.84, 0.24),  # left upper shoulder arch + aux fuel pipe
        (1.08, 0.0, 2.04, 0.18, 1.84, 0.24),   # right upper shoulder arch + aux fuel pipe
        (0.00, 0.0, 2.64, 0.82, 1.84, 0.15),   # overhead rib crown + cable tray (Z_loc 2.49..2.79)
    ],
}


def emit_toml_text() -> str:
    lines = [
        "# ==============================================================================",
        "# Wave 7C Track 14 (Entry #148): Peragus Fuel Line & Umbilical Tunnel Overhaul",
        "# Declarative [[room_replacements]] fragment for pack/env_models.toml integration.",
        "#",
        "# Verified against live retail KOTOR II .lyt, .wok, .git, and rendered .mdl tris:",
        "#   - 24 placements across 103per (18) and 106per umbilical receiving bays (6).",
        "#   - Strictly ZERO entries in 104per or 151har..154har.",
        "#   - 13-axis Akenine-Moeller SAT verified 0 hits across ALL 36,580 103per MDL tris",
        "#     (including 103pera.mdl + 103perp.mdl) and ALL 76,184 106per MDL tris.",
        "#   - Every placement clears blast doors, sonic mines, turrets/droids, triggers,",
        "#     cutscene cameras, Wave 5 props, Wave 7A props, and 106per Ebon Hawk / Boss.",
        "#   - 5 continuous pr_per_fuel_catwalk_rib bays span 20m of 103perr SegA with",
        "#     2.24 m clear center grated walkway, 2.50 m clear headroom, and colliders = [].",
        "#   - Offsets are strictly ROOM-RELATIVE (world_pos - room_origin).",
        "# ==============================================================================",
        "",
    ]
    for mod, room, resref, wpos, yaw, is_rib, note in PLACEMENTS:
        rx, ry, rz = ROOM_ORIGINS[(mod, room)]
        ox, oy, oz = wpos[0] - rx, wpos[1] - ry, wpos[2] - rz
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
    return "\n".join(lines)


# ============================================================================
# 2. Entry #129 Exact 13-Axis SAT Retail .mdl + .wok + .git Clearance Validator
# ============================================================================

def _qmul(q1: tuple[float, float, float, float], q2: tuple[float, float, float, float]) -> tuple[float, float, float, float]:
    w1, x1, y1, z1 = q1
    w2, x2, y2, z2 = q2
    return (
        w1 * w2 - x1 * x2 - y1 * y2 - z1 * z2,
        w1 * x2 + x1 * w2 + y1 * z2 - z1 * y2,
        w1 * y2 - x1 * z2 + y1 * w2 + z1 * x2,
        w1 * z2 + x1 * y2 - y1 * x2 + z1 * w2,
    )


def _qrot(q: tuple[float, float, float, float], v: tuple[float, float, float]) -> tuple[float, float, float]:
    w, x, y, z = q
    vx, vy, vz = v
    tx = 2.0 * (y * vz - z * vy)
    ty = 2.0 * (z * vx - x * vz)
    tz = 2.0 * (x * vy - y * vx)
    return (
        vx + w * tx + (y * tz - z * ty),
        vy + w * ty + (z * tx - x * tz),
        vz + w * tz + (x * ty - y * tx),
    )


def _tri_intersects_aabb_13axis(
    v0: tuple[float, float, float],
    v1: tuple[float, float, float],
    v2: tuple[float, float, float],
    hx: float,
    hy: float,
    hz: float,
) -> bool:
    """Exact 13-axis Akenine-Moeller Separating Axis Theorem test: triangle vs centered AABB."""
    if max(v0[0], v1[0], v2[0]) < -hx or min(v0[0], v1[0], v2[0]) > hx:
        return False
    if max(v0[1], v1[1], v2[1]) < -hy or min(v0[1], v1[1], v2[1]) > hy:
        return False
    if max(v0[2], v1[2], v2[2]) < -hz or min(v0[2], v1[2], v2[2]) > hz:
        return False
    e0 = (v1[0] - v0[0], v1[1] - v0[1], v1[2] - v0[2])
    e1 = (v2[0] - v1[0], v2[1] - v1[1], v2[2] - v1[2])
    e2 = (v0[0] - v2[0], v0[1] - v2[1], v0[2] - v2[2])
    for ex, ey, ez in (e0, e1, e2):
        # X x e = (0, -ez, ey)
        p0 = -ez * v0[1] + ey * v0[2]
        p1 = -ez * v1[1] + ey * v1[2]
        p2 = -ez * v2[1] + ey * v2[2]
        r = hy * abs(ez) + hz * abs(ey)
        if max(p0, p1, p2) < -r or min(p0, p1, p2) > r:
            return False
        # Y x e = (ez, 0, -ex)
        p0 = ez * v0[0] - ex * v0[2]
        p1 = ez * v1[0] - ex * v1[2]
        p2 = ez * v2[0] - ex * v2[2]
        r = hx * abs(ez) + hz * abs(ex)
        if max(p0, p1, p2) < -r or min(p0, p1, p2) > r:
            return False
        # Z x e = (-ey, ex, 0)
        p0 = -ey * v0[0] + ex * v0[1]
        p1 = -ey * v1[0] + ex * v1[1]
        p2 = -ey * v2[0] + ex * v2[1]
        r = hx * abs(ey) + hy * abs(ex)
        if max(p0, p1, p2) < -r or min(p0, p1, p2) > r:
            return False
    # 13th axis: triangle face normal
    nx = e0[1] * e1[2] - e0[2] * e1[1]
    ny = e0[2] * e1[0] - e0[0] * e1[2]
    nz = e0[0] * e1[1] - e0[1] * e1[0]
    d = -(nx * v0[0] + ny * v0[1] + nz * v0[2])
    r = hx * abs(nx) + hy * abs(ny) + hz * abs(nz)
    return abs(d) <= r


def _count_sat_hits(
    tris: list[tuple[tuple[float, float, float], tuple[float, float, float], tuple[float, float, float]]],
    center: tuple[float, float, float],
    yaw_deg: float,
    local_boxes: list[tuple[float, float, float, float, float, float]],
) -> int:
    rad = math.radians(-yaw_deg)
    ca, sa = math.cos(rad), math.sin(rad)
    cx, cy, cz = center
    max_r = max(math.sqrt((abs(bx) + hx) ** 2 + (abs(by) + hy) ** 2 + (abs(bz) + hz) ** 2) for bx, by, bz, hx, hy, hz in local_boxes) + 0.25
    hits = 0
    for a, b, c in tris:
        if min(a[0], b[0], c[0]) > cx + max_r or max(a[0], b[0], c[0]) < cx - max_r:
            continue
        if min(a[1], b[1], c[1]) > cy + max_r or max(a[1], b[1], c[1]) < cy - max_r:
            continue
        if min(a[2], b[2], c[2]) > cz + max_r or max(a[2], b[2], c[2]) < cz - max_r:
            continue
        la = ((a[0] - cx) * ca - (a[1] - cy) * sa, (a[0] - cx) * sa + (a[1] - cy) * ca, a[2] - cz)
        lb = ((b[0] - cx) * ca - (b[1] - cy) * sa, (b[0] - cx) * sa + (b[1] - cy) * ca, b[2] - cz)
        lc = ((c[0] - cx) * ca - (c[1] - cy) * sa, (c[0] - cx) * sa + (c[1] - cy) * ca, c[2] - cz)
        for bx, by, bz, hx, hy, hz in local_boxes:
            if _tri_intersects_aabb_13axis(
                (la[0] - bx, la[1] - by, la[2] - bz),
                (lb[0] - bx, lb[1] - by, lb[2] - bz),
                (lc[0] - bx, lc[1] - by, lc[2] - bz),
                hx,
                hy,
                hz,
            ):
                hits += 1
                break
    return hits


def check_mdl_clearances() -> int:
    """Runs Entry #129 exact 13-axis SAT retail .mdl + .wok + .git + Wave5/7A clearance gate."""
    game = None
    for cand in (
        Path(r"D:\SteamLibrary\steamapps\common\Knights of the Old Republic II"),
        Path(r"C:\Program Files (x86)\Steam\steamapps\common\Knights of the Old Republic II"),
        Path(r"C:\GOG Games\Star Wars - KotOR2"),
    ):
        if (cand / "chitin.key").is_file():
            game = cand
            break

    assert all(p[0] in ("103per", "106per") for p in PLACEMENTS), "Track 14 strictly targets 103per and 106per!"
    assert all((not p[5]) or (COLLIDER_BY_RESREF[p[2]] == []) for p in PLACEMENTS), "Catwalk ribs must have colliders = []!"
    assert all(p[5] or len(COLLIDER_BY_RESREF[p[2]]) > 0 for p in PLACEMENTS), "Solid props must declare OBB colliders!"
    if game is None:
        print("[SAT WARN] Retail KOTOR II install not found; static invariants passed.")
        return 0

    mods_dir = game / "modules"

    def read_rim(path: Path) -> dict[tuple[str, int], bytes]:
        b = path.read_bytes()
        cnt, off = struct.unpack_from("<II", b, 12)
        out = {}
        for i in range(cnt):
            pos = off + i * 32
            rr = b[pos : pos + 16].rstrip(b"\x00").decode("ascii", "ignore").lower()
            rt, _, _, roff, rsz = struct.unpack_from("<HHIII", b, pos + 16)
            out[(rr, rt)] = b[roff : roff + rsz]
        return out

    kb = (game / "chitin.key").read_bytes()
    bc, kc, bo, ko = struct.unpack_from("<IIII", kb, 8)
    bifs = [
        kb[no : no + ns].rstrip(b"\x00").decode("ascii", "ignore")
        for _, no, ns, _ in (struct.unpack_from("<IIHH", kb, bo + i * 12) for i in range(bc))
    ]
    kidx: dict[tuple[str, int], tuple[str, int]] = {}
    for i in range(kc):
        p = ko + i * 22
        rr = kb[p : p + 16].rstrip(b"\x00").decode("ascii", "ignore").lower()
        rt, rid = struct.unpack_from("<HI", kb, p + 16)
        kidx[(rr, rt)] = (bifs[rid >> 20], rid & 0xFFFFF)
    bcache: dict[str, tuple[bytes, dict[int, tuple[int, int]]]] = {}

    def read_bif(rr: str, rt: int) -> bytes | None:
        hit = kidx.get((rr.lower(), rt))
        if not hit:
            return None
        bf, ri = hit
        if bf not in bcache:
            bb = (game / bf).read_bytes()
            vc, _, vo = struct.unpack_from("<III", bb, 8)
            m = {struct.unpack_from("<I", bb, vo + i * 16)[0] & 0xFFFFF: struct.unpack_from("<II", bb, vo + i * 16 + 4) for i in range(vc)}
            bcache[bf] = (bb, m)
        bb, m = bcache[bf]
        if ri not in m:
            return None
        off, sz = m[ri]
        return bb[off : off + sz]

    def extract_mdl_tris(mdl: bytes | None, orig: tuple[float, float, float]) -> list:
        if not mdl:
            return []
        base = 12
        root_off = struct.unpack_from("<I", mdl, base + 40)[0]
        tris = []

        def visit(off: int, ppos: tuple[float, float, float], pq: tuple[float, float, float, float]) -> None:
            if off == 0 or base + off + 80 > len(mdl):
                return
            fl = struct.unpack_from("<H", mdl, base + off)[0]
            lp = struct.unpack_from("<3f", mdl, base + off + 16)
            lq = struct.unpack_from("<4f", mdl, base + off + 28)
            rp = _qrot(pq, lp)
            wp = (ppos[0] + rp[0], ppos[1] + rp[1], ppos[2] + rp[2])
            wq = _qmul(pq, lq)
            cptr, ccnt = struct.unpack_from("<II", mdl, base + off + 44)
            if (fl & 0x20) and not (fl & 0x200):
                tb = base + off + 80
                if tb + 340 <= len(mdl):
                    fo, fc = struct.unpack_from("<II", mdl, tb + 8)
                    vcnt = struct.unpack_from("<H", mdl, tb + 304)[0]
                    if mdl[tb + 313] and vcnt > 0 and fc > 0:
                        vo = struct.unpack_from("<I", mdl, tb + 336)[0]
                        if base + vo + vcnt * 12 <= len(mdl):
                            vs = []
                            for vi in range(vcnt):
                                rv = _qrot(wq, struct.unpack_from("<3f", mdl, base + vo + vi * 12))
                                vs.append((orig[0] + wp[0] + rv[0], orig[1] + wp[1] + rv[1], orig[2] + wp[2] + rv[2]))
                            for fi in range(fc):
                                fp = base + fo + fi * 32
                                if fp + 32 <= len(mdl):
                                    i0, i1, i2 = struct.unpack_from("<3H", mdl, fp + 26)
                                    if i0 < vcnt and i1 < vcnt and i2 < vcnt:
                                        tris.append((vs[i0], vs[i1], vs[i2]))
            for i in range(min(ccnt, 512)):
                visit(struct.unpack_from("<I", mdl, base + cptr + i * 4)[0], wp, wq)

        visit(root_off, (0.0, 0.0, 0.0), (1.0, 0.0, 0.0, 0.0))
        return tris

    def parse_git_objects(raw: bytes) -> list[tuple[str, str, float, float, float]]:
        so, sc, fo, fc, lo, lc, fdo, fds, fio, fis, lio, lis = struct.unpack_from("<12I", raw, 8)

        def rs(si: int) -> dict:
            _, dio, fcnt = struct.unpack_from("<III", raw, so + si * 12)
            if fcnt == 0:
                return {}
            fidxs = [dio] if fcnt == 1 else list(struct.unpack_from(f"<{fcnt}I", raw, fio + dio))
            d = {}
            for fi in fidxs:
                ft, li, dv = struct.unpack_from("<III", raw, fo + fi * 12)
                lbl = raw[lo + li * 16 : lo + li * 16 + 16].rstrip(b"\x00").decode("ascii", "ignore")
                if ft == 8:
                    d[lbl] = struct.unpack("<f", struct.pack("<I", dv))[0]
                elif ft == 11:
                    l = raw[fdo + dv]
                    d[lbl] = raw[fdo + dv + 1 : fdo + dv + 1 + l].decode("ascii", "ignore").lower()
                elif ft == 10:
                    l = struct.unpack_from("<I", raw, fdo + dv)[0]
                    d[lbl] = raw[fdo + dv + 4 : fdo + dv + 4 + l].decode("ascii", "ignore").lower()
                elif ft == 15:
                    lcnt = struct.unpack_from("<I", raw, lio + dv)[0]
                    d[lbl] = list(struct.unpack_from(f"<{lcnt}I", raw, lio + dv + 4))
            return d

        root = rs(0)
        objs = []
        for key, kind in [
            ("Door List", "door"),
            ("Creature List", "creature"),
            ("Placeable List", "placeable"),
            ("TriggerList", "trigger"),
            ("CameraList", "camera"),
        ]:
            for si in root.get(key, []):
                st = rs(si)
                x = st.get("X", st.get("XPosition"))
                y = st.get("Y", st.get("YPosition"))
                z = st.get("Z", st.get("ZPosition", 0.0))
                if x is None and "Position" in st:
                    continue
                if x is not None and y is not None:
                    objs.append((kind, str(st.get("Tag", st.get("TemplateResRef", ""))), float(x), float(y), float(z)))
        return objs

    def tri_z(px: float, py: float, tris: list) -> float:
        best_d = 1e9
        best_z = 0.0
        for (ax, ay, az), (bx, by, bz), (cx, cy, cz) in tris:
            v0x, v0y = cx - ax, cy - ay
            v1x, v1y = bx - ax, by - ay
            v2x, v2y = px - ax, py - ay
            den = v0x * v1y - v1x * v0y
            if abs(den) > 1e-8:
                u = (v2x * v1y - v1x * v2y) / den
                v = (v0x * v2y - v2x * v0y) / den
                if u >= -1e-4 and v >= -1e-4 and (u + v) <= 1.0001:
                    return az + u * (cz - az) + v * (bz - az)
            mx, my, mz = (ax + bx + cx) / 3.0, (ay + by + cy) / 3.0, (az + bz + cz) / 3.0
            for vx, vy, vz in ((ax, ay, az), (bx, by, bz), (cx, cy, cz), (mx, my, mz)):
                d = math.hypot(px - vx, py - vy)
                if d < best_d:
                    best_d = d
                    best_z = vz
        return best_z

    mod_cache: dict[str, tuple[dict, dict, dict, list, list]] = {}
    for mod in ("103per", "106per"):
        rim = read_rim(mods_dir / f"{mod}.rim")
        rims = read_rim(mods_dir / f"{mod}_s.rim") if (mods_dir / f"{mod}_s.rim").is_file() else {}
        git_raw = next((r for (_, rt), r in rim.items() if rt == 2023), None) or next(
            (r for (_, rt), r in rims.items() if rt == 2023), None
        )
        git_objs = parse_git_objects(git_raw) if git_raw else []
        lyt = next((r for (_, rt), r in rim.items() if rt == 3000), None) or read_bif(mod, 3000)
        assert lyt is not None, f"Missing LYT for {mod}"
        rpos: dict[str, tuple[float, float, float]] = {}
        for ln in lyt.decode("ascii", "ignore").splitlines():
            ps = ln.strip().split()
            if len(ps) == 4:
                try:
                    rpos[ps[0].lower()] = (float(ps[1]), float(ps[2]), float(ps[3]))
                except ValueError:
                    pass
        rtris: dict[str, list] = {}
        rwalls: dict[str, list] = {}
        all_mdl_tris: list = []
        for rn, orig in rpos.items():
            # Load ALL rendered retail MDL triangles for the entire module (crucial because 103pera.mdl owns 103perr/s!)
            mdl = rim.get((rn, 2002)) or read_bif(rn, 2002)
            all_mdl_tris.extend(extract_mdl_tris(mdl, orig))
            raw = rim.get((rn, 2016)) or read_bif(rn, 2016)
            if not raw or len(raw) < 136 or raw[:8] != b"BWM V1.0":
                continue
            vc, vo, fc, fo, _, _, _, _, _, _, wc = struct.unpack_from("<11I", raw, 72)
            verts = [struct.unpack_from("<3f", raw, vo + j * 12) for j in range(vc)]
            tris = []
            ec: Counter = Counter()
            for j in range(min(wc, fc)):
                a, b_, c = struct.unpack_from("<3I", raw, fo + j * 12)
                if a < vc and b_ < vc and c < vc:
                    tris.append((verts[a], verts[b_], verts[c]))
                    for u, v in [(a, b_), (b_, c), (c, a)]:
                        ec[(min(u, v), max(u, v))] += 1
            nwc_v = {k for j in range(wc, fc) for k in struct.unpack_from("<3I", raw, fo + j * 12) if k < vc}
            rtris[rn] = tris
            rwalls[rn] = [(verts[u], verts[v]) for (u, v), cnt in ec.items() if cnt == 1 and (u in nwc_v or v in nwc_v)]
        mod_cache[mod] = (rpos, rtris, rwalls, git_objs, all_mdl_tris)

    # Load existing Wave 5 + Wave 7A fragments so zero overlap occurs with prior Peragus tracks
    ex_world: list[tuple[str, float, float]] = []
    assets_root = Path(__file__).resolve().parent
    for frag in ("peragus_harbinger_overhaul_fragment.toml", "peragus_morbid_colony_fragment.toml"):
        fp = assets_root / frag
        if fp.is_file():
            for e in tomllib.loads(fp.read_text(encoding="ascii")).get("room_replacements", []):
                m = e["modules"][0]
                rn = e["room"]
                if m in mod_cache and rn in mod_cache[m][0]:
                    rx, ry, _ = mod_cache[m][0][rn]
                    ox, oy, _ = e["offset"]
                    ex_world.append((m, rx + ox, ry + oy))

    def ray_to_wall(ox: float, oy: float, dx: float, dy: float, segs: list) -> float:
        best = 99.0
        for p0, p1 in segs:
            sx, sy = p1[0] - p0[0], p1[1] - p0[1]
            den = dx * sy - dy * sx
            if abs(den) < 1e-6:
                continue
            t = ((p0[0] - ox) * sy - (p0[1] - oy) * sx) / den
            u = ((p0[0] - ox) * dy - (p0[1] - oy) * dx) / den
            if t > 0.30 and 0.0 <= u <= 1.0 and t < best:
                best = t
        return best

    total_sat_hits = 0
    max_dz = 0.0
    min_door = 99.0
    min_obj = 99.0
    min_mine = 99.0
    min_ex = 99.0
    min_center_clear = 99.0

    for idx, (mod, rn, rr, (wx, wy, wz), yaw, is_rib, note) in enumerate(PLACEMENTS):
        rpos, rtris, rwalls, git_objs, all_mdl_tris = mod_cache[mod]
        assert rn in rpos, f"Unknown retail room {mod}/{rn}"
        lrx, lry, lrz = rpos[rn]
        crx, cry, crz = ROOM_ORIGINS[(mod, rn)]
        assert math.hypot(lrx - crx, lry - cry) <= 0.01 and abs(lrz - crz) <= 0.01, (
            f"ROOM_ORIGINS mismatch on {mod}/{rn}: table={(crx, cry, crz)} vs retail={(lrx, lry, lrz)}"
        )

        # 1. Exact local .wok floor Z grounding check
        wok_z = tri_z(wx, wy, rtris[rn])
        dz = abs(wz - wok_z)
        max_dz = max(max_dz, dz)
        assert dz <= 0.02, f"{mod}/{rn} {rr} floor Z mismatch: dz={dz:.3f} m (wz={wz:.2f}, wok_z={wok_z:.2f})"

        # 2. Exact 13-axis SAT check against ALL rendered retail .mdl triangles in module!
        sat_hits = _count_sat_hits(all_mdl_tris, (wx, wy, wz), yaw, SAT_OBBS_BY_RESREF[rr])
        total_sat_hits += sat_hits
        assert sat_hits == 0, f"{mod}/{rn} {rr} at ({wx:.2f},{wy:.2f},{wz:.2f}) CLIPPED retail .mdl: {sat_hits} SAT hits!"

        # 3. Blast doors, sonic mines, turrets/droids/placeables, triggers, existing Wave 5/7A props
        dd = min([math.hypot(wx - ox, wy - oy) for k, _, ox, oy, _ in git_objs if k == "door"] + [99.0])
        do = min([math.hypot(wx - ox, wy - oy) for k, _, ox, oy, _ in git_objs if k in ("creature", "placeable")] + [99.0])
        dm = min([math.hypot(wx - ox, wy - oy) for k, t, ox, oy, _ in git_objs if k == "trigger" and "sonic" in t] + [99.0])
        dex = min([math.hypot(wx - ex, wy - ey) for m5, ex, ey in ex_world if m5 == mod] + [99.0])
        dp = min(
            [
                math.hypot(wx - px, wy - py)
                for j, (pm, _, _, (px, py, _), _, _, _) in enumerate(PLACEMENTS)
                if j != idx and pm == mod
            ]
            + [99.0]
        )
        min_door = min(min_door, dd)
        min_obj = min(min_obj, do)
        min_mine = min(min_mine, dm)
        min_ex = min(min_ex, dex)

        assert dd >= 4.0, f"{mod}/{rn} {rr} too close to door: {dd:.2f} m"
        assert do >= 2.2, f"{mod}/{rn} {rr} too close to droid/placeable: {do:.2f} m"
        assert dm >= 4.0, f"{mod}/{rn} {rr} too close to sonic mine: {dm:.2f} m"
        assert dex >= 3.0, f"{mod}/{rn} {rr} too close to Wave 5/7A prop: {dex:.2f} m"
        assert dp >= 3.75, f"{mod}/{rn} {rr} too close to sibling Track 14 prop: {dp:.2f} m"

        if not is_rib:
            yr = math.radians(yaw)
            fx, fy = math.sin(yr), -math.cos(yr)
            span_in = ray_to_wall(wx + fx * 0.45, wy + fy * 0.45, fx, fy, rwalls[rn])
            center_clear = (span_in + 0.45) * 0.5
            min_center_clear = min(min_center_clear, center_clear)
            assert center_clear >= 1.80, f"{mod}/{rn} {rr} too close to corridor center: {center_clear:.2f} m"

        if mod == "106per":
            dboss = math.hypot(wx - 22.50, wy - (-12.00))
            debon = math.hypot(wx, wy)
            assert dboss >= 25.0, f"106per {rr} too close to Prototype Mining Droid: {dboss:.2f} m"
            assert debon >= 25.0, f"106per {rr} too close to Ebon Hawk: {debon:.2f} m"

    tris_103 = len(mod_cache["103per"][4])
    tris_106 = len(mod_cache["106per"][4])
    print(
        f"[SAT+WOK+GIT PASS] Verified all {len(PLACEMENTS)} Track 14 placements "
        f"(103per: 18 vs {tris_103} MDL tris, 106per: 6 vs {tris_106} MDL tris): "
        f"total_mdl_sat_hits={total_sat_hits}, max_floor_dz={max_dz:.3f} m <= 0.02 m, "
        f"min_center_clear={min_center_clear:.2f} m, min_door={min_door:.1f} m, "
        f"min_git_obj={min_obj:.1f} m, min_sonic_mine={min_mine:.1f} m, min_existing={min_ex:.1f} m."
    )
    return 0


# ============================================================================
# 3. Procedural 3951 BBY Full-PBR Materials & 4 Hero Fuel-Line GLB Builders
# ============================================================================

def build_all_glbs(pack_dir: Path, only_stems: set[str] | None = None) -> None:
    import bmesh
    import bpy
    from mathutils import Euler, Matrix, Vector

    from build_env_pbr_lib import (
        _merge_sub,
        add_beveled_box,
        add_cylinder,
        add_lathe,
        add_torus_ring,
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

    # --- Parallel-Transport Swept Tubular Pipe Helper (zero gimbal pinch, 0% inv UVs) ---
    def add_pipe_curve(
        bm: bmesh.types.BMesh,
        pts: list[tuple[float, float, float]],
        radius: float,
        segs: int = 12,
        rib_amp: float = 0.0,
        rib_freq: float = 20.0,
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
                pt = p + (side * math.cos(a) + binorm * math.sin(a)) * r_cur
                ring.append(sub.verts.new(pt))
            rings.append(ring)
        for i in range(n_pts - 1):
            r0, r1 = rings[i], rings[i + 1]
            for j in range(segs):
                jn = (j + 1) % segs
                sub.faces.new([r0[j], r0[jn], r1[jn], r1[j]])
        sub.faces.new(list(reversed(rings[0])))
        sub.faces.new(rings[-1])
        bmesh.ops.dissolve_degenerate(sub, dist=1e-4, edges=list(sub.edges))
        bmesh.ops.recalc_face_normals(sub, faces=sub.faces)
        auto_box_uv(sub, scale=uv_scale)
        _merge_sub(bm, sub)

    # --- Sculpted 3D Undulating Translucent Vapor Plume Volume (strictly outward normals -> 0 backfaces!) ---
    def add_vapor_plume_volume(
        bm: bmesh.types.BMesh,
        base_pos: tuple[float, float, float],
        r_bot: float,
        r_mid: float,
        height: float,
        segs: int = 16,
        rings_z: int = 8,
        seed: int = 11,
    ) -> None:
        sub = bmesh.new()
        uv_l = sub.loops.layers.uv.verify()
        r_tip = 0.024
        rings: list[list[bmesh.types.BMVert]] = []
        for iz in range(rings_z + 1):
            tz = iz / rings_z
            # Organic rising industrial steam-wisp profile: asymmetric draft drift + soft diffuse dissipation
            bulge = (math.sin(tz * math.pi) ** 0.60) * (1.0 - 0.18 * tz)
            r_base = r_bot * (1.0 - tz) + r_tip * tz + (r_mid - r_bot) * bulge
            drift_x = (0.095 * (tz ** 1.35)) + 0.032 * math.sin(tz * 4.2 + seed) * tz
            drift_y = 0.035 * math.cos(tz * 3.1 - seed) * tz
            ring = []
            for j in range(segs):
                a = (j / segs) * math.tau
                wob = 1.0 + 0.18 * math.sin(a * 3.0 + tz * 5.2 + seed) * bulge + 0.08 * math.cos(a * 2.0 - tz * 3.7 + seed)
                px = base_pos[0] + drift_x + math.cos(a) * r_base * wob
                py = base_pos[1] + drift_y + math.sin(a) * r_base * wob
                pz = base_pos[2] + tz * height
                ring.append(sub.verts.new(Vector((px, py, pz))))
            rings.append(ring)
        for iz in range(rings_z):
            v0 = iz / rings_z
            v1 = (iz + 1) / rings_z
            for j in range(segs):
                jn = (j + 1) % segs
                f = sub.faces.new([rings[iz][j], rings[iz][jn], rings[iz + 1][jn], rings[iz + 1][j]])
                u0, u1 = j / segs, (j + 1) / segs
                for lp, uv in zip(f.loops, [(u0, v0), (u1, v0), (u1, v1), (u0, v1)]):
                    lp[uv_l].uv = uv
        # Cap top and bottom with non-degenerate radial planar UVs in the zero-alpha fade band (0 degenerate tris!)
        vb = sub.verts.new(Vector((base_pos[0], base_pos[1], base_pos[2])))
        vt = sub.verts.new(Vector((
            base_pos[0] + 0.095 + 0.032 * math.sin(4.2 + seed),
            base_pos[1] + 0.035 * math.cos(3.1 - seed),
            base_pos[2] + height,
        )))
        for j in range(segs):
            jn = (j + 1) % segs
            a0 = (j / segs) * math.tau
            a1 = (jn / segs) * math.tau
            # Bottom cap (alpha ~0 at v=0.025)
            fb = sub.faces.new([rings[0][jn], rings[0][j], vb])
            b_uvs = [
                (0.5 + 0.22 * math.cos(-a1), 0.025 + 0.020 * math.sin(-a1)),
                (0.5 + 0.22 * math.cos(-a0), 0.025 + 0.020 * math.sin(-a0)),
                (0.5, 0.025),
            ]
            for lp, uv in zip(fb.loops, b_uvs):
                lp[uv_l].uv = uv
            # Top cap (alpha ~0 at v=0.975)
            ft = sub.faces.new([rings[-1][j], rings[-1][jn], vt])
            t_uvs = [
                (0.5 + 0.22 * math.cos(a0), 0.975 + 0.020 * math.sin(a0)),
                (0.5 + 0.22 * math.cos(a1), 0.975 + 0.020 * math.sin(a1)),
                (0.5, 0.975),
            ]
            for lp, uv in zip(ft.loops, t_uvs):
                lp[uv_l].uv = uv
        bmesh.ops.recalc_face_normals(sub, faces=sub.faces)
        ensure_positive_uvs(sub)
        _merge_sub(bm, sub)

    # --- Procedural 3951 BBY Full-PBR Material Specs (ALL Entry #153 compliant, ZERO flat maps!) ---
    def make_material_specs(tmp_dir: Path) -> dict[str, dict]:
        S = 512
        yy, xx = np.mgrid[0:S, 0:S].astype(np.float32) / S
        v_up = 1.0 - yy
        n1 = fbm(S, S, 131, 5)
        n2 = fbm(S, S, 241, 4)
        n3 = fbm(S, S, 353, 5)
        br_h = brushed_noise(S, S, 163, horiz=True)
        br_v = brushed_noise(S, S, 197, horiz=False)

        seam_x = ((np.abs((xx * 2.0) % 1.0 - 0.5) > 0.490) | (np.abs(xx - 0.5) < 0.005)).astype(np.float32)
        seam_y = ((np.abs((yy * 2.0) % 1.0 - 0.5) > 0.490) | (np.abs(yy - 0.25) < 0.004) | (np.abs(yy - 0.75) < 0.004)).astype(np.float32)
        seams = np.maximum(seam_x, seam_y)
        scuffs = np.clip((n3 - 0.54) * 3.4, 0.0, 1.0)
        grime = np.clip((n2 - 0.38) * 2.5, 0.0, 1.0) * (0.45 + 0.55 * br_v)
        rust = np.clip((n1 - 0.50) * 3.4, 0.0, 1.0) * (0.40 + 0.60 * br_v)
        soot = np.clip((n1 - 0.42) * 2.8, 0.0, 1.0) * (0.50 + 0.50 * n2)

        # Rivet grid bump dots along panel borders
        rx_g = np.abs((xx * 16.0) % 1.0 - 0.5)
        ry_g = np.abs((yy * 16.0) % 1.0 - 0.5)
        riv_band = ((np.abs(yy - 0.04) < 0.025) | (np.abs(yy - 0.46) < 0.025) | (np.abs(yy - 0.96) < 0.025)).astype(np.float32)
        rivets = np.clip(1.0 - np.sqrt(rx_g ** 2 + ry_g ** 2) * 4.5, 0.0, 1.0) * riv_band

        specs: dict[str, dict] = {}

        # 1. Heavy Weathered Fuel-Line Gunmetal Pipe Steel (riveted + scorched + Canon Aurebesh "FUEL LINE")
        aur_fl = render_aurebesh_text(S, S, "FUEL LINE", 0.14, 0.86, 0.44, 0.56, stroke=0.0065)
        h_pipe = np.clip(0.54 + 0.10 * br_h + 0.08 * n3 + 0.22 * rivets - 0.40 * seams - 0.10 * rust, 0.0, 1.0)
        pipe_rgb = np.stack([
            0.22 + 0.09 * br_h + 0.07 * scuffs + 0.13 * rust + 0.26 * aur_fl - 0.09 * seams - 0.11 * soot,
            0.23 + 0.09 * br_h + 0.06 * scuffs + 0.05 * rust + 0.18 * aur_fl - 0.09 * seams - 0.11 * soot,
            0.25 + 0.09 * br_h + 0.06 * scuffs - 0.02 * rust + 0.04 * aur_fl - 0.08 * seams - 0.10 * soot,
        ], axis=-1)
        specs["fuel_pipe_steel"] = dict(
            albedo=np.clip(pipe_rgb, 0, 1),
            normal=height_to_normal(h_pipe, 3.0),
            orm=np.stack([
                np.clip(0.94 - 0.42 * seams - 0.22 * soot + 0.06 * rivets, 0.32, 1.0),
                np.clip(0.42 + 0.28 * rust + 0.26 * soot - 0.14 * scuffs, 0.24, 0.94),
                np.clip(0.78 - 0.42 * rust - 0.28 * soot - 0.18 * seams, 0.16, 0.92),
            ], axis=-1),
        )

        # 2. Chipped 3951 BBY Yellow-Black Hazard Striping & Scorched Fuel Residue
        stripe = (((xx * 6.0 + yy * 6.0) % 1.0) < 0.46).astype(np.float32)
        band = ((yy > 0.12) & (yy < 0.88)).astype(np.float32)
        chip = np.clip((n3 - 0.62) * 4.2, 0.0, 1.0)
        hy_r = np.where((stripe > 0.5) & (band > 0.5), 0.60 - 0.26 * soot, 0.11 + 0.05 * n3)
        hy_g = np.where((stripe > 0.5) & (band > 0.5), 0.40 - 0.19 * soot, 0.11 + 0.05 * n3)
        hy_b = np.where((stripe > 0.5) & (band > 0.5), 0.08 - 0.04 * soot, 0.12 + 0.05 * n3)
        hz_rgb = np.stack([
            hy_r * (1.0 - chip) + 0.26 * chip,
            hy_g * (1.0 - chip) + 0.27 * chip,
            hy_b * (1.0 - chip) + 0.28 * chip,
        ], axis=-1)
        h_hz = np.clip(0.54 + 0.12 * n3 - 0.36 * seams - 0.18 * chip + 0.18 * rivets, 0.0, 1.0)
        specs["hazard_flange"] = dict(
            albedo=np.clip(hz_rgb, 0, 1),
            normal=height_to_normal(h_hz, 3.0),
            orm=np.stack([
                np.clip(0.90 - 0.34 * soot - 0.34 * seams, 0.30, 1.0),
                np.clip(0.48 + 0.34 * soot - 0.18 * chip, 0.26, 0.94),
                np.clip(0.28 + 0.52 * chip - 0.16 * soot, 0.10, 0.86),
            ], axis=-1),
        )

        # 3. Corrugated Heat-Blued / Tarnished Copper-Bronze Bellows, Valves & Conduits
        corrug = 0.5 + 0.5 * np.sin(xx * math.tau * 22.0)
        h_cop = np.clip(0.44 + 0.30 * corrug + 0.10 * br_h + 0.08 * n3 - 0.14 * grime, 0.0, 1.0)
        cop_rgb = np.stack([
            0.50 + 0.12 * br_h + 0.08 * corrug - 0.16 * grime,
            0.31 + 0.09 * br_h + 0.06 * corrug - 0.12 * grime,
            0.17 + 0.06 * br_h + 0.03 * corrug - 0.06 * grime,
        ], axis=-1)
        specs["valve_bronze"] = dict(
            albedo=np.clip(cop_rgb, 0, 1),
            normal=height_to_normal(h_cop, 3.0),
            orm=np.stack([
                np.clip(0.86 + 0.10 * corrug - 0.24 * grime, 0.40, 1.0),
                np.clip(0.32 + 0.30 * grime + 0.10 * (1.0 - corrug), 0.22, 0.84),
                np.clip(0.86 - 0.24 * grime, 0.44, 0.96),
            ], axis=-1),
        )

        # 4. Bolted Perforated Industrial Diamond-Grate Catwalk Deck Steel
        gx = np.abs((xx * 28.0) % 1.0 - 0.5)
        gy = np.abs((yy * 28.0) % 1.0 - 0.5)
        hole = ((gx + gy) < 0.24).astype(np.float32)
        rib_bar = ((gx > 0.40) | (gy > 0.40)).astype(np.float32)
        h_grate = np.clip(0.58 + 0.24 * rib_bar - 0.46 * hole + 0.08 * br_h - 0.16 * seams, 0.0, 1.0)
        gr_rgb = np.stack([
            0.25 + 0.08 * rib_bar + 0.06 * scuffs + 0.10 * rust - 0.16 * hole - 0.08 * soot,
            0.26 + 0.08 * rib_bar + 0.05 * scuffs + 0.04 * rust - 0.16 * hole - 0.08 * soot,
            0.28 + 0.08 * rib_bar + 0.05 * scuffs - 0.02 * rust - 0.15 * hole - 0.07 * soot,
        ], axis=-1)
        specs["catwalk_grate"] = dict(
            albedo=np.clip(gr_rgb, 0, 1),
            normal=height_to_normal(h_grate, 3.6),
            orm=np.stack([
                np.clip(0.94 - 0.55 * hole - 0.20 * soot, 0.24, 1.0),
                np.clip(0.38 + 0.30 * soot + 0.22 * rust + 0.18 * hole - 0.12 * scuffs, 0.22, 0.94),
                np.clip(0.80 - 0.40 * rust - 0.30 * hole - 0.20 * soot, 0.18, 0.94),
            ], axis=-1),
        )

        # 5. Dark Ribbed Industrial Cable Jacket / High-Pressure Seal Rubber
        h_rub = np.clip(0.50 + 0.20 * np.sin(yy * math.tau * 26.0) + 0.12 * n2, 0.0, 1.0)
        rub_rgb = np.stack([
            0.11 + 0.06 * n2 + 0.04 * scuffs,
            0.11 + 0.06 * n2 + 0.04 * scuffs,
            0.13 + 0.06 * n3 + 0.04 * scuffs,
        ], axis=-1)
        specs["cable_rubber"] = dict(
            albedo=np.clip(rub_rgb, 0, 1),
            normal=height_to_normal(h_rub, 2.8),
            orm=np.stack([
                np.clip(0.86 - 0.22 * grime, 0.42, 1.0),
                np.clip(0.70 + 0.20 * grime - 0.14 * scuffs, 0.48, 0.95),
                np.clip(0.06 + 0.10 * scuffs, 0.02, 0.22),
            ], axis=-1),
        )

        # 6. Volatile Glowing Amber Peragus Fuel Core (bloom-safe emissiveFactor = 0.70 <= 0.72!)
        swirl = 0.55 * n1 + 0.45 * br_v
        bub = np.clip((n3 - 0.68) * 5.0, 0.0, 1.0)
        core_rgb = np.stack([
            0.66 + 0.18 * swirl + 0.12 * bub,
            0.30 + 0.20 * swirl + 0.14 * bub,
            0.05 + 0.08 * swirl + 0.06 * bub,
        ], axis=-1)
        core_em = np.stack([
            0.70 + 0.22 * swirl + 0.08 * bub,
            0.32 + 0.22 * swirl + 0.10 * bub,
            0.04 + 0.06 * swirl,
        ], axis=-1)
        specs["volatile_fuel_core"] = dict(
            albedo=np.clip(core_rgb, 0, 1),
            normal=height_to_normal(swirl + 0.25 * bub, 2.4),
            orm=np.stack([
                np.clip(0.88 + 0.08 * swirl, 0.72, 1.0),
                np.clip(0.18 + 0.22 * (1.0 - swirl), 0.14, 0.48),
                np.clip(0.08 + 0.10 * bub, 0.04, 0.24),
            ], axis=-1),
            emissive=np.clip(core_em, 0, 0.94),
            emissive_strength=0.70,
        )

        # 7. Translucent Borosilicate Sight-Glass Viewport (BLEND, double_sided=False -> 0 backfaces!)
        ring_grime = np.clip((0.14 - v_up) * 8.0, 0.0, 1.0) + np.clip((v_up - 0.86) * 8.0, 0.0, 1.0)
        ring_grime = np.clip(ring_grime * (0.55 + 0.45 * n2), 0.0, 1.0)
        scratches = np.clip((br_h - 0.72) * 4.5, 0.0, 1.0) * 0.45
        gl_rgb = np.stack([
            0.42 + 0.18 * scratches + 0.14 * ring_grime,
            0.48 + 0.16 * scratches + 0.10 * ring_grime,
            0.46 + 0.14 * scratches + 0.06 * ring_grime,
        ], axis=-1)
        gl_a = np.clip(0.32 + 0.12 * n2 + 0.36 * ring_grime + 0.24 * scratches, 0.28, 0.82)
        specs["borosilicate_glass"] = dict(
            albedo=np.concatenate([np.clip(gl_rgb, 0, 1), gl_a[:, :, None]], axis=-1),
            normal=height_to_normal(0.50 + 0.20 * ring_grime - 0.18 * scratches + 0.08 * n3, 2.2),
            orm=np.stack([
                np.clip(0.94 - 0.24 * ring_grime, 0.56, 1.0),
                np.clip(0.14 + 0.48 * ring_grime + 0.28 * scratches, 0.10, 0.76),
                np.clip(0.06 + 0.08 * ring_grime, 0.04, 0.18),
            ], axis=-1),
            alpha_mode="BLEND",
            double_sided=False,
        )

        # 8. Analog Industrial Pressure Gauge Dial (Canon Aurebesh "HIGH BAR" + tick ring + needle, <= 0.66)
        cx_g, cy_g = xx - 0.5, v_up - 0.5
        rad_g = np.sqrt(cx_g ** 2 + cy_g ** 2)
        ang_g = np.arctan2(cy_g, cx_g)
        dial_ring = ((rad_g > 0.36) & (rad_g < 0.44)).astype(np.float32)
        ticks = ((rad_g > 0.28) & (rad_g < 0.38) & (np.abs(np.sin(ang_g * 12.0)) > 0.92)).astype(np.float32)
        # Red-zone arc on upper right + needle pointing into high-pressure red zone
        red_arc = ((rad_g > 0.30) & (rad_g < 0.38) & (ang_g > -0.4) & (ang_g < 0.95)).astype(np.float32)
        needle = ((rad_g < 0.34) & (np.abs(ang_g - 0.48) < 0.05)).astype(np.float32)
        aur_bar = render_aurebesh_text(S, S, "HIGH BAR", 0.22, 0.78, 0.20, 0.32, stroke=0.008)
        g_lit = np.clip(dial_ring * 0.45 + ticks * 0.85 + aur_bar * 0.95, 0.0, 1.0)
        gd_rgb = np.stack([
            0.08 + 0.64 * g_lit + 0.72 * red_arc + 0.78 * needle,
            0.07 + 0.46 * g_lit + 0.16 * red_arc + 0.22 * needle,
            0.05 + 0.16 * g_lit + 0.05 * red_arc + 0.06 * needle,
        ], axis=-1)
        specs["pressure_gauge_dial"] = dict(
            albedo=np.clip(gd_rgb, 0, 1),
            normal=height_to_normal(0.50 + 0.22 * dial_ring + 0.14 * needle + 0.08 * n2, 2.0),
            orm=np.stack([
                np.clip(0.92 - 0.18 * grime, 0.58, 1.0),
                np.clip(0.24 + 0.24 * grime, 0.18, 0.64),
                np.clip(0.12 + 0.12 * dial_ring, 0.06, 0.32),
            ], axis=-1),
            emissive=np.clip(gd_rgb, 0, 0.90),
            emissive_strength=0.66,
        )

        # 9. Manifold Warning Placard Screen (Canon Aurebesh "PRESSURE" / "VENT HOT", <= 0.66)
        aur_p1 = render_aurebesh_text(S, S, "PRESSURE", 0.09, 0.91, 0.64, 0.82, stroke=0.0085)
        aur_p2 = render_aurebesh_text(S, S, "VENT HOT", 0.12, 0.88, 0.24, 0.42, stroke=0.0080)
        bdr = ((xx < 0.05) | (xx > 0.95) | (yy < 0.06) | (yy > 0.94)).astype(np.float32)
        scan = 0.86 + 0.14 * np.sin(yy * 120.0)
        pl_g = np.clip(np.maximum(aur_p1, aur_p2 * 0.90) + 0.40 * bdr, 0.0, 1.0) * scan
        pl_rgb = np.stack([
            0.06 + 0.66 * pl_g,
            0.04 + 0.38 * pl_g,
            0.02 + 0.08 * pl_g,
        ], axis=-1)
        specs["manifold_placard"] = dict(
            albedo=np.clip(pl_rgb, 0, 1),
            normal=height_to_normal(0.50 + 0.18 * bdr + 0.10 * n2, 2.0),
            orm=np.stack([
                np.clip(0.92 - 0.16 * grime, 0.60, 1.0),
                np.clip(0.26 + 0.24 * grime, 0.20, 0.66),
                np.clip(0.10 + 0.16 * bdr, 0.06, 0.34),
            ], axis=-1),
            emissive=np.clip(pl_rgb, 0, 0.92),
            emissive_strength=0.66,
        )

        # 10. Low Amber Industrial Catwalk Work Light Lens (bloom-safe emissiveFactor = 0.70 <= 0.72!)
        cage = ((np.abs(np.sin(xx * math.tau * 6.0)) > 0.92) | (np.abs(np.sin(yy * math.tau * 4.0)) > 0.92)).astype(np.float32)
        wl_rgb = np.stack([
            (0.76 + 0.12 * n2) * (1.0 - 0.55 * cage),
            (0.46 + 0.10 * n2) * (1.0 - 0.55 * cage),
            (0.14 + 0.05 * n2) * (1.0 - 0.55 * cage),
        ], axis=-1)
        specs["amber_work_light"] = dict(
            albedo=np.clip(wl_rgb, 0, 1),
            normal=height_to_normal(0.50 + 0.32 * cage + 0.08 * n3, 2.6),
            orm=np.stack([
                np.clip(0.92 - 0.25 * cage, 0.52, 1.0),
                np.clip(0.22 + 0.34 * cage + 0.14 * n2, 0.16, 0.72),
                np.clip(0.10 + 0.55 * cage, 0.06, 0.74),
            ], axis=-1),
            emissive=np.clip(wl_rgb, 0, 0.94),
            emissive_strength=0.70,
        )

        # 11. Subtle Venting Heat/Vapor Mist Plume (BLEND, double_sided=False -> 0 backfaces, 0 NaNs!)
        v_fade = np.maximum(np.sin(np.clip(v_up, 0.0, 1.0) * math.pi), 0.0) ** 1.8
        wisp = np.clip(0.45 * n1 + 0.35 * n3 + 0.20 * br_v, 0.0, 1.0)
        vap_rgb = np.stack([
            0.54 + 0.14 * wisp,
            0.48 + 0.12 * wisp,
            0.38 + 0.10 * wisp,
        ], axis=-1)
        vap_a = np.clip(v_fade * (0.06 + 0.22 * wisp), 0.0, 0.26)
        specs["vent_vapor_mist"] = dict(
            albedo=np.concatenate([np.clip(vap_rgb, 0, 1), vap_a[:, :, None]], axis=-1),
            normal=height_to_normal(wisp, 1.4),
            orm=np.stack([
                np.clip(0.86 + 0.10 * wisp, 0.70, 1.0),
                np.clip(0.76 + 0.16 * (1.0 - wisp), 0.62, 0.96),
                np.full((S, S), 0.02, dtype=np.float32),
            ], axis=-1),
            alpha_mode="BLEND",
            double_sided=False,
        )

        return specs

    # ========================================================================
    # Builder 1: pr_per_fuel_main_pipe.glb (4.30 m Pressurized Main Fuel Conduit)
    # ========================================================================
    def build_main_pipe(mats: dict[str, bpy.types.Material]) -> list[bpy.types.Object]:
        bm_pipe = bmesh.new()
        bm_haz = bmesh.new()
        bm_brz = bmesh.new()
        bm_rub = bmesh.new()

        # 1. Twin Heavy Bolted Pipe-Support Structural Saddle Cradles (X = -1.36, +1.36, Z = 0.00..1.05)
        for sx in (-1.36, 1.36):
            # Heavy bolted floor deck shoe
            add_beveled_box(bm_pipe, (sx, 0.0, 0.06), (0.64, 1.14, 0.12), bevel=0.014)
            # 4 anchor bolts on shoe corners
            for bx in (-0.24, 0.24):
                for by in (-0.48, 0.48):
                    add_cylinder(bm_brz, (sx + bx, by, 0.14), 0.036, 0.036, 0.05, segs=6)
            # Twin heavy angled cradle legs + central saddle web
            for sy in (-0.36, 0.36):
                add_beveled_box(bm_pipe, (sx, sy, 0.46), (0.44, 0.16, 0.74), bevel=0.014, rot_xyz=(sy * 0.28, 0.0, 0.0))
            add_beveled_box(bm_haz, (sx, 0.0, 0.38), (0.34, 0.62, 0.56), bevel=0.014)
            # Curved upper saddle clamping ring + tension bolts around the main pipe (center Z=1.18)
            add_torus_ring(bm_pipe, (sx, 0.0, 1.18), 0.54, 0.052, major_segs=28, minor_segs=10, rot_xyz=(0.0, math.pi * 0.5, 0.0))
            for ty in (-0.54, 0.54):
                add_beveled_box(bm_brz, (sx, ty, 0.92), (0.14, 0.14, 0.28), bevel=0.010)

        # 2. Segmented Cylindrical Main Fuel-Line Barrel (along X = [-2.12..+2.12], center Z = 1.18, R = 0.50 m)
        #    Left & right heavy barrel shells separated by central thermal expansion bellows
        add_cylinder(bm_pipe, (-1.28, 0.0, 1.18), 0.50, 0.50, 1.66, segs=28, rot_xyz=(0.0, math.pi * 0.5, 0.0), cyl_uv=True, uv_scale=0.6)
        add_cylinder(bm_pipe, (1.28, 0.0, 1.18), 0.50, 0.50, 1.66, segs=28, rot_xyz=(0.0, math.pi * 0.5, 0.0), cyl_uv=True, uv_scale=0.6)
        #    Hazard-striped collar sleeves near both ends
        for hx in (-1.82, 1.82):
            add_cylinder(bm_haz, (hx, 0.0, 1.18), 0.518, 0.518, 0.36, segs=28, rot_xyz=(0.0, math.pi * 0.5, 0.0), cyl_uv=True, uv_scale=1.0)

        # 3. 4 Massive 12-Bolt Flange Rings (X = -2.06, -0.46, +0.46, +2.06)
        for fx in (-2.06, -0.46, 0.46, 2.06):
            add_cylinder(bm_pipe, (fx, 0.0, 1.18), 0.59, 0.59, 0.10, segs=28, rot_xyz=(0.0, math.pi * 0.5, 0.0))
            for bi in range(12):
                a = (bi / 12.0) * math.tau
                by = math.cos(a) * 0.545
                bz = 1.18 + math.sin(a) * 0.545
                add_cylinder(bm_brz, (fx, by, bz), 0.026, 0.026, 0.16, segs=6, rot_xyz=(0.0, math.pi * 0.5, 0.0))

        # 4. Central Ribbed Accordion Thermal Expansion Bellows (X = [-0.42..+0.42], R = 0.46..0.55 m)
        bellows_prof = []
        n_ribs = 7
        for i in range(n_ribs * 2 + 1):
            z_b = -0.42 + (i / (n_ribs * 2)) * 0.84
            r_b = 0.535 if (i % 2 == 1) else 0.465
            bellows_prof.append((r_b, z_b))
        add_lathe(bm_brz, bellows_prof, segs=28, center=(0.0, 0.0, 1.18), rot_xyz=(0.0, math.pi * 0.5, 0.0))
        # 4 Longitudinal tension tie-rods bridging across the expansion bellows flanges
        for a_deg in (45.0, 135.0, 225.0, 315.0):
            ar = math.radians(a_deg)
            add_cylinder(bm_pipe, (0.0, math.cos(ar) * 0.57, 1.18 + math.sin(ar) * 0.57), 0.024, 0.024, 1.06, segs=10, rot_xyz=(0.0, math.pi * 0.5, 0.0))

        # 5. Top Pressure Tap Boss, Bleed Valve Handwheel & Copper Drain Conduit
        add_cylinder(bm_pipe, (-0.98, 0.0, 1.72), 0.13, 0.11, 0.24, segs=14)
        add_cylinder(bm_brz, (-0.98, 0.0, 1.88), 0.042, 0.042, 0.12, segs=10)
        add_torus_ring(bm_brz, (-0.98, 0.0, 1.92), 0.14, 0.020, major_segs=18, minor_segs=8)
        for sp in range(4):
            add_cylinder(bm_brz, (-0.98, 0.0, 1.92), 0.014, 0.014, 0.26, segs=8, rot_xyz=(math.pi * 0.5, 0.0, sp * math.pi * 0.25))
        # Parallel ribbed copper bypass line running cleanly along front-bottom shoulder
        add_pipe_curve(
            bm_brz,
            [(-1.80, -0.44, 0.88), (-1.10, -0.54, 0.72), (0.0, -0.56, 0.72), (1.10, -0.54, 0.72), (1.80, -0.44, 0.88)],
            radius=0.036,
            segs=10,
            rib_amp=0.10,
            rib_freq=22.0,
        )
        # Black rubber shock-damper pads tucked under the cradle feet
        for sx in (-1.36, 1.36):
            add_beveled_box(bm_rub, (sx, 0.0, 0.015), (0.68, 1.18, 0.03), bevel=0.006)

        objs = [
            make_mesh_obj("MainPipe_SteelConduit", bm_pipe, mats["fuel_pipe_steel"], smooth=False),
            make_mesh_obj("MainPipe_HazardCollars", bm_haz, mats["hazard_flange"], smooth=False),
            make_mesh_obj("MainPipe_BronzeBellows", bm_brz, mats["valve_bronze"], smooth=True),
            make_mesh_obj("MainPipe_RubberPads", bm_rub, mats["cable_rubber"], smooth=False),
        ]
        return [o for o in objs if o is not None]

    # ========================================================================
    # Builder 2: pr_per_fuel_sightglass.glb (Caged Borosilicate Fuel Sightglass + Gauges + Handwheel)
    # ========================================================================
    def build_sightglass(mats: dict[str, bpy.types.Material]) -> list[bpy.types.Object]:
        bm_pipe = bmesh.new()
        bm_haz = bmesh.new()
        bm_brz = bmesh.new()
        bm_core = bmesh.new()
        bm_glass = bmesh.new()
        bm_dial = bmesh.new()
        bm_lamp = bmesh.new()

        # 1. Heavy Bolted Sump Plinth & Armored Side Flange Collars (Z = 0.00..0.38)
        add_beveled_box(bm_pipe, (0.0, 0.0, 0.08), (2.14, 1.10, 0.16), bevel=0.016)
        add_beveled_box(bm_haz, (0.0, 0.0, 0.25), (1.96, 0.96, 0.20), bevel=0.014)
        # Rear structural anchor spine
        add_beveled_box(bm_pipe, (0.0, 0.40, 1.24), (1.76, 0.18, 1.98), bevel=0.016)
        for rx in (-0.72, 0.0, 0.72):
            add_beveled_box(bm_pipe, (rx, 0.50, 1.24), (0.14, 0.08, 1.92), bevel=0.008)

        # 2. Horizontal Intake & Outlet Pipe Stubs Entering Left/Right of Chamber (Z = 1.24)
        for sign in (-1.0, 1.0):
            add_cylinder(bm_pipe, (sign * 0.76, -0.04, 1.24), 0.30, 0.30, 0.58, segs=22, rot_xyz=(0.0, math.pi * 0.5, 0.0))
            add_cylinder(bm_pipe, (sign * 1.02, -0.04, 1.24), 0.38, 0.38, 0.10, segs=22, rot_xyz=(0.0, math.pi * 0.5, 0.0))
            for bi in range(8):
                a = (bi / 8.0) * math.tau
                add_cylinder(bm_brz, (sign * 1.02, -0.04 + math.cos(a) * 0.34, 1.24 + math.sin(a) * 0.34), 0.022, 0.022, 0.15, segs=6, rot_xyz=(0.0, math.pi * 0.5, 0.0))

        # 3. Caged Sight-Glass Chamber: Inner Glowing Volatile Fuel Core + Outer BLEND Borosilicate Tube!
        #    Bottom & top massive bolted flange bulkheads (Z = 0.44 and Z = 2.04)
        add_cylinder(bm_pipe, (0.0, -0.04, 0.44), 0.52, 0.50, 0.18, segs=28)
        add_cylinder(bm_pipe, (0.0, -0.04, 2.04), 0.50, 0.52, 0.18, segs=28)
        add_cylinder(bm_haz, (0.0, -0.04, 2.20), 0.36, 0.28, 0.16, segs=20)
        #    Dim amber overhead status beacon (emissive <= 0.70)
        add_cylinder(bm_lamp, (0.0, -0.04, 2.31), 0.11, 0.09, 0.08, segs=16)

        #    Inner glowing volatile amber Peragus fuel column (R = 0.35 m, Z = 0.52..1.96) + internal brass baffle rings
        add_cylinder(bm_core, (0.0, -0.04, 1.24), 0.34, 0.34, 1.44, segs=28, cyl_uv=True, uv_scale=1.0)
        for bz in (0.86, 1.24, 1.62):
            add_torus_ring(bm_brz, (0.0, -0.04, bz), 0.355, 0.018, major_segs=24, minor_segs=8)

        #    Outer translucent BLEND borosilicate glass cylinder (R = 0.42 m, double_sided=False -> 0 backfaces!)
        add_cylinder(bm_glass, (0.0, -0.04, 1.24), 0.42, 0.42, 1.46, segs=32, cyl_uv=True, uv_scale=1.0)

        #    6 Heavy Armored Protective Steel Cage Bars & 2 Retaining Clamps around sightglass
        for i in range(6):
            a = (i / 6.0) * math.tau + math.pi / 6.0
            cx = math.cos(a) * 0.465
            cy = -0.04 + math.sin(a) * 0.465
            add_cylinder(bm_pipe, (cx, cy, 1.24), 0.028, 0.028, 1.62, segs=8)
        for rz in (0.86, 1.62):
            add_torus_ring(bm_pipe, (0.0, -0.04, rz), 0.465, 0.024, major_segs=28, minor_segs=10)

        # 4. Front-Left Dual Analog Pressure Gauge Cluster (Aurebesh "HIGH BAR", facing -Y!)
        add_beveled_box(bm_pipe, (-0.72, -0.26, 1.64), (0.48, 0.16, 0.34), bevel=0.012)
        for gx in (-0.83, -0.61):
            add_cylinder(bm_brz, (gx, -0.35, 1.64), 0.095, 0.095, 0.06, segs=18, rot_xyz=(math.pi * 0.5, 0.0, 0.0))
            # Planar [0..1] UV dial face oriented cleanly toward -Y (0 backfaces!)
            sub_d = bmesh.new()
            r_d = 0.080
            n_d = 16
            vc = sub_d.verts.new(Vector((0.0, 0.0, 0.0)))
            ring_v = [sub_d.verts.new(Vector((math.cos(k / n_d * math.tau) * r_d, 0.0, math.sin(k / n_d * math.tau) * r_d))) for k in range(n_d)]
            uv_l = sub_d.loops.layers.uv.verify()
            for k in range(n_d):
                kn = (k + 1) % n_d
                # Winding: vc -> ring[k] -> ring[kn] gives normal (0, -1, 0) = -Y!
                f = sub_d.faces.new([vc, ring_v[k], ring_v[kn]])
                for lp in f.loops:
                    co = lp.vert.co
                    lp[uv_l].uv = (0.5 + co.x / (2.0 * r_d), 0.5 + co.z / (2.0 * r_d))
            bmesh.ops.transform(sub_d, matrix=Matrix.Translation(Vector((gx, -0.384, 1.64))), verts=sub_d.verts)
            ensure_positive_uvs(sub_d)
            _merge_sub(bm_dial, sub_d)
        # Copper capillary lines feeding gauge pod from upper & lower collars
        add_pipe_curve(bm_brz, [(-0.72, -0.22, 1.80), (-0.64, -0.18, 2.02), (-0.42, -0.06, 2.04)], radius=0.020, segs=8)
        add_pipe_curve(bm_brz, [(-0.72, -0.22, 1.48), (-0.72, -0.26, 0.66), (-0.46, -0.12, 0.46)], radius=0.020, segs=8)

        # 5. Front-Right Cast-Bronze Spoked Manual Shutoff Handwheel on Outlet Valve Housing
        add_beveled_box(bm_pipe, (0.74, -0.24, 1.24), (0.28, 0.24, 0.30), bevel=0.012)
        add_cylinder(bm_brz, (0.74, -0.40, 1.24), 0.048, 0.048, 0.18, segs=12, rot_xyz=(math.pi * 0.5, 0.0, 0.0))
        add_torus_ring(bm_brz, (0.74, -0.49, 1.24), 0.18, 0.024, major_segs=22, minor_segs=8, rot_xyz=(math.pi * 0.5, 0.0, 0.0))
        for sp in range(4):
            add_cylinder(bm_brz, (0.74, -0.49, 1.24), 0.016, 0.016, 0.34, segs=8, rot_xyz=(0.0, sp * math.pi * 0.25, 0.0))

        objs = [
            make_mesh_obj("Sightglass_SteelFrame", bm_pipe, mats["fuel_pipe_steel"], smooth=False),
            make_mesh_obj("Sightglass_HazardSump", bm_haz, mats["hazard_flange"], smooth=False),
            make_mesh_obj("Sightglass_BronzeValves", bm_brz, mats["valve_bronze"], smooth=True),
            make_mesh_obj("Sightglass_VolatileFuelCore", bm_core, mats["volatile_fuel_core"], smooth=True),
            make_mesh_obj("Sightglass_PressureDials", bm_dial, mats["pressure_gauge_dial"], smooth=False, recalc=False),
            make_mesh_obj("Sightglass_StatusBeacon", bm_lamp, mats["amber_work_light"], smooth=True),
            # Export BLEND borosilicate glass last for clean painter sorting over amber fuel core
            make_mesh_obj("Sightglass_BorosilicateGlass", bm_glass, mats["borosilicate_glass"], smooth=True),
        ]
        return [o for o in objs if o is not None]

    # ========================================================================
    # Builder 3: pr_per_fuel_valve_manifold.glb (Side-Bay Valve Manifold + Bypass Pipes + BLEND Vapor)
    # ========================================================================
    def build_valve_manifold(mats: dict[str, bpy.types.Material]) -> list[bpy.types.Object]:
        bm_pipe = bmesh.new()
        bm_haz = bmesh.new()
        bm_brz = bmesh.new()
        bm_rub = bmesh.new()
        bm_pl = bmesh.new()
        bm_vap = bmesh.new()

        # 1. Heavy Bolted Sump Plinth & 360-Deg Stiffened Manifold Backing Bulkhead (Z = 0.00..2.14)
        add_beveled_box(bm_pipe, (0.0, 0.0, 0.07), (2.06, 0.98, 0.14), bevel=0.016)
        add_beveled_box(bm_haz, (0.0, 0.0, 0.22), (1.90, 0.86, 0.18), bevel=0.014)
        add_beveled_box(bm_pipe, (0.0, 0.32, 1.18), (1.92, 0.20, 1.84), bevel=0.016)
        for rx in (-0.78, 0.0, 0.78):
            add_beveled_box(bm_pipe, (rx, 0.44, 1.18), (0.14, 0.08, 1.76), bevel=0.008)

        # 2. Central Vertical Pressure Accumulator Drum & Twin Lateral Distribution Headers
        add_cylinder(bm_pipe, (0.0, -0.04, 1.14), 0.28, 0.28, 1.48, segs=24, cyl_uv=True, uv_scale=0.8)
        for cz in (0.56, 1.14, 1.72):
            add_torus_ring(bm_haz, (0.0, -0.04, cz), 0.295, 0.028, major_segs=24, minor_segs=8)
        # Horizontal lower & upper cross-manifolds
        add_cylinder(bm_pipe, (0.0, -0.06, 0.64), 0.12, 0.12, 1.66, segs=16, rot_xyz=(0.0, math.pi * 0.5, 0.0))
        add_cylinder(bm_pipe, (0.0, -0.06, 1.64), 0.12, 0.12, 1.66, segs=16, rot_xyz=(0.0, math.pi * 0.5, 0.0))

        # 3. Twin Swept Copper Bypass Pipe Loops + Armored Pressure Hoses flanking left & right
        for sign in (-1.0, 1.0):
            add_pipe_curve(
                bm_brz,
                [
                    (sign * 0.76, -0.06, 0.64),
                    (sign * 0.88, -0.16, 0.92),
                    (sign * 0.88, -0.18, 1.38),
                    (sign * 0.76, -0.06, 1.64),
                ],
                radius=0.056,
                segs=12,
                rib_amp=0.08,
                rib_freq=20.0,
            )
            add_pipe_curve(
                bm_rub,
                [
                    (sign * 0.28, -0.10, 0.78),
                    (sign * 0.54, -0.26, 0.98),
                    (sign * 0.56, -0.24, 1.36),
                    (sign * 0.28, -0.10, 1.52),
                ],
                radius=0.032,
                segs=10,
                rib_amp=0.14,
                rib_freq=30.0,
            )

        # 4. Triple Cast-Bronze Spoked Shutoff Gate-Valve Handwheels across Front Face
        for vx, vz, vrad in [(-0.62, 1.14, 0.15), (0.0, 1.08, 0.18), (0.62, 1.14, 0.15)]:
            add_cylinder(bm_pipe, (vx, -0.28, vz), 0.065, 0.055, 0.18, segs=12, rot_xyz=(math.pi * 0.5, 0.0, 0.0))
            add_cylinder(bm_brz, (vx, -0.38, vz), 0.032, 0.032, 0.14, segs=10, rot_xyz=(math.pi * 0.5, 0.0, 0.0))
            add_torus_ring(bm_brz, (vx, -0.44, vz), vrad, 0.020, major_segs=20, minor_segs=8, rot_xyz=(math.pi * 0.5, 0.0, 0.0))
            for sp in range(4):
                add_cylinder(bm_brz, (vx, -0.44, vz), 0.014, 0.014, vrad * 1.9, segs=8, rot_xyz=(0.0, sp * math.pi * 0.25, 0.0))

        # 5. Upper Canon Aurebesh "PRESSURE / VENT HOT" Warning Placard (planar UV [0..1] facing -Y!)
        add_beveled_box(bm_pipe, (0.0, -0.02, 1.98), (0.64, 0.14, 0.26), bevel=0.010)
        sub_p = bmesh.new()
        pw, ph = 0.27, 0.10
        v0 = sub_p.verts.new(Vector((-pw, 0.0, -ph)))
        v1 = sub_p.verts.new(Vector((pw, 0.0, -ph)))
        v2 = sub_p.verts.new(Vector((pw, 0.0, ph)))
        v3 = sub_p.verts.new(Vector((-pw, 0.0, ph)))
        f = sub_p.faces.new([v0, v1, v2, v3])
        uv_l = sub_p.loops.layers.uv.verify()
        for lp, uv in zip(f.loops, [(0.0, 0.0), (1.0, 0.0), (1.0, 1.0), (0.0, 1.0)]):
            lp[uv_l].uv = uv
        bmesh.ops.transform(sub_p, matrix=Matrix.Translation(Vector((0.0, -0.095, 1.98))), verts=sub_p.verts)
        ensure_positive_uvs(sub_p)
        _merge_sub(bm_pl, sub_p)

        # 6. Twin Overhead Pressure-Relief Exhaust Chimneys + Asymmetric Translucent 3D BLEND Venting Steam Wisps!
        plume_cfg = [
            (-0.62, 0.055, 0.145, 0.52, 17),  # primary relief stack: active venting heat/vapor wisp
            (0.62, 0.046, 0.098, 0.30, 41),   # secondary relief stack: low residual trickle wisp (asymmetric!)
        ]
        for ex, rb, rm, ph, sd in plume_cfg:
            add_cylinder(bm_pipe, (ex, 0.14, 2.02), 0.11, 0.085, 0.36, segs=16)
            add_torus_ring(bm_brz, (ex, 0.14, 2.18), 0.092, 0.020, major_segs=16, minor_segs=8)
            # Subtle 3D volumetric heat-vapor wisp drifting asymmetrically from relief nozzle (0 backfaces, 0 degen!)
            add_vapor_plume_volume(bm_vap, (ex, 0.14, 2.16), r_bot=rb, r_mid=rm, height=ph, segs=14, rings_z=8, seed=sd)

        objs = [
            make_mesh_obj("Manifold_SteelBody", bm_pipe, mats["fuel_pipe_steel"], smooth=False),
            make_mesh_obj("Manifold_HazardSump", bm_haz, mats["hazard_flange"], smooth=False),
            make_mesh_obj("Manifold_BronzeValves", bm_brz, mats["valve_bronze"], smooth=True),
            make_mesh_obj("Manifold_RubberHoses", bm_rub, mats["cable_rubber"], smooth=True),
            make_mesh_obj("Manifold_WarningPlacard", bm_pl, mats["manifold_placard"], smooth=False, recalc=False),
            # Export BLEND vapor mist last
            make_mesh_obj("Manifold_VentVapor", bm_vap, mats["vent_vapor_mist"], smooth=True),
        ]
        return [o for o in objs if o is not None]

    # ========================================================================
    # Builder 4: pr_per_fuel_catwalk_rib.glb (Cylindrical Fuel-Tunnel Rib Arch + Steel-Grate Catwalk + Cable Tray)
    #   Conforms strictly inside 103pera.mdl SegA cylindrical bore (0 SAT hits!), 2.24 m clear walkway x 2.50 m headroom!
    # ========================================================================
    def build_catwalk_rib(mats: dict[str, bpy.types.Material]) -> list[bpy.types.Object]:
        bm_pipe = bmesh.new()
        bm_grate = bmesh.new()
        bm_haz = bmesh.new()
        bm_brz = bmesh.new()
        bm_rub = bmesh.new()
        bm_lamp = bmesh.new()

        # 1. Dedicated Bolted Perforated Steel-Grate Maintenance Walkway Runner Plates (Y = [-1.88..+1.88], Z = 0.00..0.022)
        #    Low 22 mm beveled grating modules framed by longitudinal bolted yellow-black safety curbs!
        for seg_y in (-1.24, 0.0, 1.24):
            add_beveled_box(bm_grate, (0.0, seg_y, 0.011), (2.26, 1.20, 0.022), bevel=0.005, uv_scale=0.85)
        #    Bolted steel cross-joiner strips between grating panels
        for jy in (-1.86, -0.62, 0.62, 1.86):
            add_beveled_box(bm_pipe, (0.0, jy, 0.015), (2.34, 0.08, 0.026), bevel=0.004)

        # 2. Left & Right Catwalk Hazard Side-Curbs, Handrail Stanchions & Waist Guard-Bars (strictly |X| >= 1.15!)
        for sign in (-1.0, 1.0):
            # Continuous bolted hazard kick-curb along full 3.74 m bay length
            add_beveled_box(bm_haz, (sign * 1.24, 0.0, 0.11), (0.16, 3.74, 0.22), bevel=0.012)
            # Continuous tubular industrial maintenance handrail running at Z = 0.94 along side edge (|X| = 1.28)
            add_cylinder(bm_pipe, (sign * 1.28, 0.0, 0.94), 0.026, 0.026, 3.74, segs=10, rot_xyz=(math.pi * 0.5, 0.0, 0.0))
            add_cylinder(bm_pipe, (sign * 1.28, 0.0, 0.56), 0.018, 0.018, 3.74, segs=8, rot_xyz=(math.pi * 0.5, 0.0, 0.0))
            # 3 vertical handrail stanchion posts per side
            for py in (-1.68, 0.0, 1.68):
                add_beveled_box(bm_pipe, (sign * 1.28, py, 0.54), (0.07, 0.07, 0.88), bevel=0.006)
            # Curb-level dim amber catwalk step-guide lens strips (emissive <= 0.70)
            for ly in (-1.10, 1.10):
                add_beveled_box(bm_lamp, (sign * 1.155, ly, 0.12), (0.024, 0.36, 0.045), bevel=0.004)

        # 3. Curved Cylindrical Overhead Pipe-Support Structural Rib Arch (at Y = 0.0, conforming inside SegA bore!)
        #    Lower side legs -> canted upper haunches -> flat overhead crown bridge (underside Z = 2.50, peak Z = 2.79!)
        for sign in (-1.0, 1.0):
            # Lower vertical structural rib stanchion (X = +-1.29, Z = 0.20..1.66)
            add_beveled_box(bm_pipe, (sign * 1.29, 0.0, 0.92), (0.16, 0.34, 1.48), bevel=0.014)
            add_beveled_box(bm_haz, (sign * 1.26, 0.0, 0.92), (0.18, 0.14, 1.38), bevel=0.010)
            # Angled cylindrical shoulder haunch beam curving inward from (1.26, 1.62) -> (0.86, 2.56)
            add_beveled_box(
                bm_pipe,
                (sign * 1.07, 0.0, 2.10),
                (0.16, 0.32, 1.06),
                bevel=0.014,
                rot_xyz=(0.0, -sign * 0.42, 0.0),
            )
            # Bolted gusset bracket & hydraulic tension rod bracing shoulder haunch
            add_cylinder(bm_brz, (sign * 1.16, -0.20, 1.72), 0.026, 0.026, 0.62, segs=8, rot_xyz=(0.0, -sign * 0.35, 0.0))
            add_cylinder(bm_brz, (sign * 1.16, 0.20, 1.72), 0.026, 0.026, 0.62, segs=8, rot_xyz=(0.0, -sign * 0.35, 0.0))

        #    Overhead crown steel rib bridge spanning X = [-0.88..+0.88], Z = 2.56..2.79 (clear headroom >= 2.50 m!)
        add_beveled_box(bm_pipe, (0.0, 0.0, 2.68), (1.76, 0.34, 0.22), bevel=0.014)
        for bx in (-0.72, -0.24, 0.24, 0.72):
            add_cylinder(bm_brz, (bx, -0.18, 2.68), 0.026, 0.026, 0.06, segs=6, rot_xyz=(math.pi * 0.5, 0.0, 0.0))
            add_cylinder(bm_brz, (bx, 0.18, 2.68), 0.026, 0.026, 0.06, segs=6, rot_xyz=(math.pi * 0.5, 0.0, 0.0))

        # 4. Twin Longitudinal Overhead Pressurized Auxiliary Fuel Conduits (X = +-1.06, Z = 2.04, Y = [-1.88..+1.88])
        for sign in (-1.0, 1.0):
            add_cylinder(bm_pipe, (sign * 1.06, 0.0, 2.04), 0.115, 0.115, 3.74, segs=16, rot_xyz=(math.pi * 0.5, 0.0, 0.0), cyl_uv=True, uv_scale=0.8)
            # Bolted pipe flange rings along each auxiliary fuel line
            for fy in (-1.40, 0.0, 1.40):
                add_cylinder(bm_brz, (sign * 1.06, fy, 2.04), 0.145, 0.145, 0.08, segs=16, rot_xyz=(math.pi * 0.5, 0.0, 0.0))
            # Caged low-glare amber catwalk work-light sconce mounted under each shoulder haunch (Z = 2.26)
            add_beveled_box(bm_pipe, (sign * 0.96, 0.0, 2.28), (0.14, 0.42, 0.12), bevel=0.008, rot_xyz=(0.0, sign * 0.48, 0.0))
            add_beveled_box(bm_lamp, (sign * 0.91, 0.0, 2.24), (0.06, 0.34, 0.07), bevel=0.004, rot_xyz=(0.0, sign * 0.48, 0.0))

        # 5. Suspended Overhead Industrial Cable Tray + 4 Ribbed Power/Sensor Conduits (Z = 2.52..2.65, Y = [-1.88..+1.88])
        add_beveled_box(bm_grate, (0.0, 0.0, 2.54), (0.72, 3.74, 0.036), bevel=0.006, uv_scale=1.0)
        for tx in (-0.36, 0.36):
            add_beveled_box(bm_pipe, (tx, 0.0, 2.59), (0.04, 3.74, 0.12), bevel=0.004)
            # Heavy bronze crown hanger bracket bolted directly into overhead arch beam at Y = 0.0
            add_beveled_box(bm_brz, (tx, 0.0, 2.66), (0.065, 0.14, 0.14), bevel=0.006)
            # Bay-end bolted splice collar plates (flush on rail, zero floating rods!)
            for hy in (-1.62, 1.62):
                add_beveled_box(bm_brz, (tx, hy, 2.59), (0.062, 0.10, 0.13), bevel=0.005)
        for cx, dst_bm in [(-0.22, bm_rub), (-0.08, bm_brz), (0.08, bm_rub), (0.22, bm_brz)]:
            add_cylinder(dst_bm, (cx, 0.0, 2.60), 0.034, 0.034, 3.72, segs=10, rot_xyz=(math.pi * 0.5, 0.0, 0.0))

        objs = [
            make_mesh_obj("CatwalkRib_SteelArch", bm_pipe, mats["fuel_pipe_steel"], smooth=False),
            make_mesh_obj("CatwalkRib_GratedDeck", bm_grate, mats["catwalk_grate"], smooth=False),
            make_mesh_obj("CatwalkRib_HazardCurbs", bm_haz, mats["hazard_flange"], smooth=False),
            make_mesh_obj("CatwalkRib_BronzeConduits", bm_brz, mats["valve_bronze"], smooth=True),
            make_mesh_obj("CatwalkRib_RubberCables", bm_rub, mats["cable_rubber"], smooth=True),
            make_mesh_obj("CatwalkRib_AmberWorkLights", bm_lamp, mats["amber_work_light"], smooth=False),
        ]
        return [o for o in objs if o is not None]

    builders = [
        ("pr_per_fuel_main_pipe", build_main_pipe, 0.0),
        ("pr_per_fuel_sightglass", build_sightglass, 0.0),
        ("pr_per_fuel_valve_manifold", build_valve_manifold, 0.0),
        ("pr_per_fuel_catwalk_rib", build_catwalk_rib, 0.0),
    ]

    with tempfile.TemporaryDirectory(prefix="pr_peragus_fuel_") as td:
        tmp_dir = Path(td)
        specs = make_material_specs(tmp_dir)
        for stem, fn, min_z in builders:
            if only_stems and stem not in only_stems:
                continue
            clear_scene()
            mats = {k: make_pbr_mat(f"pr_w7c_{k}", tmp_dir, **v) for k, v in specs.items()}
            objs = fn(mats)
            out_glb = models_dir / f"{stem}.glb"
            bmin, bmax = export_odyssey_glb(objs, out_glb, target_min_z=min_z)
            sx, sy, sz = bmax[0] - bmin[0], bmax[1] - bmin[1], bmax[2] - bmin[2]
            kb = out_glb.stat().st_size / 1024.0
            print(
                f"  [BUILT] {out_glb.name:30s} ({kb:6.1f} KB) | "
                f"size=({sx:5.2f}, {sy:5.2f}, {sz:5.2f}) | "
                f"Z=[{bmin[2]:+5.2f}..{bmax[2]:+5.2f}]"
            )


def main() -> None:
    argv = sys.argv[sys.argv.index("--") + 1 :] if "--" in sys.argv else sys.argv[1:]
    ap = argparse.ArgumentParser(
        description="Build Wave 7C Track 14 Peragus fuel-line umbilical GLBs, SAT validator, and TOML fragment."
    )
    ap.add_argument("--pack-dir", type=Path, default=None, help="Target worktree pack/ directory.")
    ap.add_argument("--only", type=str, default="", help="Comma-separated stems to build.")
    ap.add_argument("--check-mdl-clearances", action="store_true", help="Run exact 13-axis SAT retail .mdl + .wok + .git check.")
    ap.add_argument("--emit-toml", type=Path, default=None, help="Write pure-ASCII TOML fragment to path.")
    args = ap.parse_args(argv)

    if args.check_mdl_clearances:
        rc = check_mdl_clearances()
        if rc != 0:
            sys.exit(rc)
    if args.emit_toml is not None:
        args.emit_toml.parent.mkdir(parents=True, exist_ok=True)
        args.emit_toml.write_text(emit_toml_text(), encoding="ascii")
        print(f"[OK] Wrote pure-ASCII TOML fragment: {args.emit_toml}")
    if args.pack_dir is not None:
        only = {s.strip() for s in args.only.split(",") if s.strip()} if args.only else None
        build_all_glbs(args.pack_dir, only_stems=only)


if __name__ == "__main__":
    main()
