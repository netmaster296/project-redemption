#!/usr/bin/env python3
"""
Project Redemption -- Wave 7B Track 11: Harbinger Diplomat / VIP Suites (152har)
"Wasteland of Luxury" Clean-Room 3951 BBY Asset Builder, MDL+WOK Clearance Validator & TOML Emitter.

Creative Mandate (Jack, Entry #133):
  Upgrade the 4 Harbinger VIP / Diplomat Suites (152har23 Exile's Quarters, 152har25 SE Suite,
  152har17 NW Suite, 152har24 NE Suite) into abandoned Senatorial luxury cabins contrasting rich
  Corellian mahogany, burgundy velvet/leather, brushed brass, and dim recessed warm sconces against
  the cold military durasteel warship hull.

Hero GLBs built (Blender 4.5 CPU-only `-t 4`, native Odyssey +Z-up, front = -Y, <= 12k tris each):
  1. pack/models/pr_har152_vip_paneling.glb  -- Mahogany & burgundy-gold jacquard wall panels + dim sconces
  2. pack/models/pr_har152_vip_bed.glb       -- Brass-inlaid diplomat bed, rumpled blanket, sedation hypospray
  3. pack/models/pr_har152_vip_lounge.glb    -- Tufted leather settee, low bronze table, spilled wine, datapads
  4. pack/models/pr_har152_vip_holodesk.glb  -- Ornate writing desk, open luggage, Aurebesh holo, Z=+0.008m rug

Usage:
  # Build all 4 GLBs (Blender 4.5 CPU-only):
  & "C:\\Program Files\\Blender Foundation\\Blender 4.5\\blender.exe" --background -t 4 --python-exit-code 1 `
      --python tools/assets/build_harbinger_diplomat_suites.py -- --pack-dir pack

  # Verify exact retail 152har .mdl + .wok + .git zero-clipping clearances & emit pure-ASCII TOML fragment:
  python tools/assets/build_harbinger_diplomat_suites.py --check-mdl-clearances `
      --emit-toml tools/assets/harbinger_diplomat_suites_fragment.toml
"""

from __future__ import annotations

import argparse
import json
import math
import struct
import sys
import tempfile
from dataclasses import dataclass
from pathlib import Path
from typing import Any

import numpy as np

REPO_ROOT = Path(__file__).resolve().parents[2]
ASSETS_DIR = Path(__file__).resolve().parent
DEFAULT_KOTOR_DIR = Path(
    r"C:\Program Files (x86)\Steam\steamapps\common\Knights of the Old Republic II"
)

# Walkable BWM surface material IDs (matching engine/formats/src/bwm.rs)
WALKABLE_MATS = {1, 3, 4, 5, 6, 9, 10, 11, 12, 13, 14, 16, 17, 18, 19}


# ---------------------------------------------------------------------------
# Placement Specification (Room-Relative Coordinates for All 4 152har VIP Suites)
# ---------------------------------------------------------------------------

@dataclass(frozen=True)
class SuitePlacement:
    room: str
    resref: str
    label: str
    dx: float
    dy: float
    yaw_deg: float
    # Expected local bounding extents (hx, hy, height) before GLB measurement fallback
    spec_hx: float
    spec_hy: float
    spec_h: float
    # Solid walkmesh colliders in GLB-local frame: [cx, cy, hx, hy, local_yaw_deg, z_min, z_max]
    colliders: tuple[tuple[float, float, float, float, float, float, float], ...]
    # Whether this is flush wall paneling (checked with tighter wall-hug window >= 0.08m)
    is_wall_panel: bool = False


# Exact solid local colliders per prop (flush wall paneling & carpet border have ZERO colliders)
COL_NONE: tuple[tuple[float, float, float, float, float, float, float], ...] = ()
COL_BED = ((0.0, 0.0, 0.99, 1.06, 0.0, 0.0, 1.38),)
COL_LOUNGE = ((0.0, 0.0, 1.04, 0.94, 0.0, 0.0, 0.94),)
# Holodesk: solid colliders ONLY on desk + luggage case (flush Z=+0.008m woven carpet stays walkable!)
COL_HOLODESK = (
    (-0.12, 0.0, 0.81, 0.45, 0.0, 0.0, 1.24),
    (1.02, 0.08, 0.30, 0.27, -14.0, 0.0, 0.48),
)


def get_suite_placements() -> list[SuitePlacement]:
    """
    Returns carefully staged, zero-clipping "Wasteland of Luxury" placements across all 4
    152har VIP / Diplomat Suites:
      - 152har23: SW Suite (Exile's Quarters, MN_PlayerRm, door on +X wall)
      - 152har25: SE Suite (exact -X mirror of 23, door on -X wall, extra footlocker at +3.88,-6.05)
      - 152har17: NW Suite (same hand as 23, door on +X wall, extra footlocker at +2.93,+5.47)
      - 152har24: NE Suite (exact -X mirror of 17, door on -X wall)

    Convention: local prop front = -Y.
      yaw_deg =    0.0 -> faces South (-Y)
      yaw_deg =  +90.0 -> faces East  (+X)
      yaw_deg =  180.0 -> faces North (+Y)
      yaw_deg =  -90.0 -> faces West  (-X)
    """
    return [
        # =====================================================================
        # 152har23 -- SW VIP Suite: EXILE'S QUARTERS (Hero Showcase Suite)
        # Door PCDoor at (+5.42, -1.52); footlocker at (-4.93, -0.20); MN_PlayerRm at (-0.18, +0.15)
        # =====================================================================
        SuitePlacement(
            room="152har23",
            resref="pr_har152_vip_bed",
            label="Exile's disturbed diplomat bed & HK-50 sedation hypospray",
            dx=-2.45,
            dy=-2.30,
            yaw_deg=90.0,
            spec_hx=0.99,
            spec_hy=1.06,
            spec_h=1.38,
            colliders=COL_BED,
        ),
        SuitePlacement(
            room="152har23",
            resref="pr_har152_vip_lounge",
            label="Exile's abandoned burgundy-leather cocktail settee & spilled wine table",
            dx=1.85,
            dy=-0.10,
            yaw_deg=-90.0,
            spec_hx=1.04,
            spec_hy=0.94,
            spec_h=0.94,
            colliders=COL_LOUNGE,
        ),
        SuitePlacement(
            room="152har23",
            resref="pr_har152_vip_holodesk",
            label="Exile's northern Senate writing desk, half-unpacked luggage & woven rug",
            dx=-1.15,
            dy=4.94,
            yaw_deg=0.0,
            spec_hx=1.36,
            spec_hy=0.80,
            spec_h=1.24,
            colliders=COL_HOLODESK,
        ),
        SuitePlacement(
            room="152har23",
            resref="pr_har152_vip_paneling",
            label="Mahogany & brass sconce wall paneling -- East South Bay",
            dx=4.76,
            dy=-5.75,
            yaw_deg=-90.0,
            spec_hx=1.00,
            spec_hy=0.07,
            spec_h=2.24,
            colliders=COL_NONE,
            is_wall_panel=True,
        ),
        SuitePlacement(
            room="152har23",
            resref="pr_har152_vip_paneling",
            label="Mahogany & brass sconce wall paneling -- North Salon Backdrop",
            dx=-0.25,
            dy=6.24,
            yaw_deg=0.0,
            spec_hx=1.00,
            spec_hy=0.07,
            spec_h=2.24,
            colliders=COL_NONE,
            is_wall_panel=True,
        ),
        SuitePlacement(
            room="152har23",
            resref="pr_har152_vip_paneling",
            label="Mahogany & brass sconce wall paneling -- West South Alcove",
            dx=-5.25,
            dy=-5.35,
            yaw_deg=90.0,
            spec_hx=1.00,
            spec_hy=0.07,
            spec_h=2.24,
            colliders=COL_NONE,
            is_wall_panel=True,
        ),

        # =====================================================================
        # 152har25 -- SE VIP Suite (Exact -X Mirror of 152har23)
        # Door at (-5.41, -1.52); footlockers at (+5.00, -0.25) and (+3.88, -6.05)
        # =====================================================================
        SuitePlacement(
            room="152har25",
            resref="pr_har152_vip_bed",
            label="SE VIP Suite diplomat bed facing entry",
            dx=2.45,
            dy=-2.30,
            yaw_deg=-90.0,
            spec_hx=0.99,
            spec_hy=1.06,
            spec_h=1.38,
            colliders=COL_BED,
        ),
        SuitePlacement(
            room="152har25",
            resref="pr_har152_vip_lounge",
            label="SE VIP Suite central burgundy cocktail lounge",
            dx=-1.85,
            dy=-0.10,
            yaw_deg=90.0,
            spec_hx=1.04,
            spec_hy=0.94,
            spec_h=0.94,
            colliders=COL_LOUNGE,
        ),
        SuitePlacement(
            room="152har25",
            resref="pr_har152_vip_holodesk",
            label="SE VIP Suite northern diplomatic writing desk & carpet",
            dx=1.15,
            dy=4.94,
            yaw_deg=0.0,
            spec_hx=1.36,
            spec_hy=0.80,
            spec_h=1.24,
            colliders=COL_HOLODESK,
        ),
        SuitePlacement(
            room="152har25",
            resref="pr_har152_vip_paneling",
            label="Mahogany & brass sconce wall paneling -- West South Bay (clear of SE locker)",
            dx=-4.76,
            dy=-5.75,
            yaw_deg=90.0,
            spec_hx=1.00,
            spec_hy=0.07,
            spec_h=2.24,
            colliders=COL_NONE,
            is_wall_panel=True,
        ),
        SuitePlacement(
            room="152har25",
            resref="pr_har152_vip_paneling",
            label="Mahogany & brass sconce wall paneling -- North Salon Backdrop",
            dx=0.25,
            dy=6.24,
            yaw_deg=0.0,
            spec_hx=1.00,
            spec_hy=0.07,
            spec_h=2.24,
            colliders=COL_NONE,
            is_wall_panel=True,
        ),

        # =====================================================================
        # 152har17 -- NW VIP Suite (Same hand as 152har23; varied salon arrangement!)
        # Door at (+5.43, -1.52); footlockers at (-5.02, -0.27) and (+2.93, +5.47)
        # =====================================================================
        SuitePlacement(
            room="152har17",
            resref="pr_har152_vip_lounge",
            label="NW VIP Suite front reception settee & wine table",
            dx=-2.35,
            dy=-2.20,
            yaw_deg=90.0,
            spec_hx=1.04,
            spec_hy=0.94,
            spec_h=0.94,
            colliders=COL_LOUNGE,
        ),
        SuitePlacement(
            room="152har17",
            resref="pr_har152_vip_bed",
            label="NW VIP Suite east-wing luxury diplomat bed",
            dx=1.80,
            dy=-0.10,
            yaw_deg=-90.0,
            spec_hx=0.99,
            spec_hy=1.06,
            spec_h=1.38,
            colliders=COL_BED,
        ),
        SuitePlacement(
            room="152har17",
            resref="pr_har152_vip_holodesk",
            label="NW VIP Suite west-north writing desk (4m clear of NE footlocker)",
            dx=-1.45,
            dy=4.94,
            yaw_deg=0.0,
            spec_hx=1.36,
            spec_hy=0.80,
            spec_h=1.24,
            colliders=COL_HOLODESK,
        ),
        SuitePlacement(
            room="152har17",
            resref="pr_har152_vip_paneling",
            label="Mahogany & brass sconce wall paneling -- East South Bay",
            dx=4.76,
            dy=-5.75,
            yaw_deg=-90.0,
            spec_hx=1.00,
            spec_hy=0.07,
            spec_h=2.24,
            colliders=COL_NONE,
            is_wall_panel=True,
        ),
        SuitePlacement(
            room="152har17",
            resref="pr_har152_vip_paneling",
            label="Mahogany & brass sconce wall paneling -- North Salon Backdrop",
            dx=-0.25,
            dy=6.24,
            yaw_deg=0.0,
            spec_hx=1.00,
            spec_hy=0.07,
            spec_h=2.24,
            colliders=COL_NONE,
            is_wall_panel=True,
        ),
        SuitePlacement(
            room="152har17",
            resref="pr_har152_vip_paneling",
            label="Mahogany & brass sconce wall paneling -- West South Alcove",
            dx=-5.25,
            dy=-5.35,
            yaw_deg=90.0,
            spec_hx=1.00,
            spec_hy=0.07,
            spec_h=2.24,
            colliders=COL_NONE,
            is_wall_panel=True,
        ),

        # =====================================================================
        # 152har24 -- NE VIP Suite (Exact -X Mirror of 152har17)
        # Door at (-5.40, -1.52); footlocker at (+4.92, -0.27)
        # =====================================================================
        SuitePlacement(
            room="152har24",
            resref="pr_har152_vip_lounge",
            label="NE VIP Suite front reception settee & wine table",
            dx=2.35,
            dy=-2.20,
            yaw_deg=-90.0,
            spec_hx=1.04,
            spec_hy=0.94,
            spec_h=0.94,
            colliders=COL_LOUNGE,
        ),
        SuitePlacement(
            room="152har24",
            resref="pr_har152_vip_bed",
            label="NE VIP Suite west-wing luxury diplomat bed",
            dx=-1.80,
            dy=-0.10,
            yaw_deg=90.0,
            spec_hx=0.99,
            spec_hy=1.06,
            spec_h=1.38,
            colliders=COL_BED,
        ),
        SuitePlacement(
            room="152har24",
            resref="pr_har152_vip_holodesk",
            label="NE VIP Suite east-north writing desk & carpet",
            dx=1.45,
            dy=4.94,
            yaw_deg=0.0,
            spec_hx=1.36,
            spec_hy=0.80,
            spec_h=1.24,
            colliders=COL_HOLODESK,
        ),
        SuitePlacement(
            room="152har24",
            resref="pr_har152_vip_paneling",
            label="Mahogany & brass sconce wall paneling -- West South Bay",
            dx=-4.76,
            dy=-5.75,
            yaw_deg=90.0,
            spec_hx=1.00,
            spec_hy=0.07,
            spec_h=2.24,
            colliders=COL_NONE,
            is_wall_panel=True,
        ),
        SuitePlacement(
            room="152har24",
            resref="pr_har152_vip_paneling",
            label="Mahogany & brass sconce wall paneling -- North Salon Backdrop",
            dx=0.25,
            dy=6.24,
            yaw_deg=0.0,
            spec_hx=1.00,
            spec_hy=0.07,
            spec_h=2.24,
            colliders=COL_NONE,
            is_wall_panel=True,
        ),
        SuitePlacement(
            room="152har24",
            resref="pr_har152_vip_paneling",
            label="Mahogany & brass sconce wall paneling -- East South Alcove",
            dx=5.25,
            dy=-5.35,
            yaw_deg=-90.0,
            spec_hx=1.00,
            spec_hy=0.07,
            spec_h=2.24,
            colliders=COL_NONE,
            is_wall_panel=True,
        ),
    ]


# ---------------------------------------------------------------------------
# Retail 152har .lyt / .git / .wok / Binary .mdl Exact Triangle Validator
# ---------------------------------------------------------------------------

def _read_rim(path: Path) -> dict[tuple[str, int], bytes]:
    raw = path.read_bytes()
    cnt, off_key = struct.unpack_from("<II", raw, 12)
    out: dict[tuple[str, int], bytes] = {}
    for i in range(cnt):
        o = off_key + i * 32
        resref = raw[o : o + 16].split(b"\0", 1)[0].decode("ascii", "ignore").lower()
        rtype, _, _rid, r_off, r_sz = struct.unpack_from("<HHIII", raw, o + 16)
        out[(resref, rtype)] = raw[r_off : r_off + r_sz]
    return out


def _load_chitin_152har(kotor_dir: Path) -> tuple[list[Path], dict[tuple[str, int], tuple[int, int]]]:
    raw = (kotor_dir / "chitin.key").read_bytes()
    bif_cnt, key_cnt, off_file_tbl, off_key_tbl = struct.unpack_from("<4I", raw, 8)
    bifs: list[Path] = []
    for i in range(bif_cnt):
        _, name_off, name_sz, _ = struct.unpack_from("<IIHH", raw, off_file_tbl + i * 12)
        name = raw[name_off : name_off + name_sz].split(b"\0", 1)[0].decode("ascii", "ignore").replace("\\", "/")
        bifs.append(kotor_dir / name)
    idx: dict[tuple[str, int], tuple[int, int]] = {}
    for i in range(key_cnt):
        off = off_key_tbl + i * 22
        rr = raw[off : off + 16].split(b"\0", 1)[0].decode("ascii", "ignore").lower()
        rt, rid = struct.unpack_from("<HI", raw, off + 16)
        if rr.startswith("152har"):
            idx[(rr, rt)] = (rid >> 20, rid & 0xFFFFF)
    return bifs, idx


def _get_bif(bifs: list[Path], idx: dict[tuple[str, int], tuple[int, int]], name: str, rt: int) -> bytes:
    bi, ri = idx[(name, rt)]
    b = bifs[bi].read_bytes()
    _, _, vt = struct.unpack_from("<III", b, 8)
    _, ro, rs, _ = struct.unpack_from("<4I", b, vt + ri * 16)
    return b[ro : ro + rs]


def _parse_gff(data: bytes) -> dict[str, Any]:
    s_off, _s_cnt, f_off, _f_cnt, l_off, l_cnt, fd_off, _fd_cnt, fi_off, _fi_cnt, li_off, _li_cnt = struct.unpack_from(
        "<12I", data, 8
    )
    labels = [
        data[l_off + i * 16 : l_off + i * 16 + 16].split(b"\0", 1)[0].decode("ascii", "ignore")
        for i in range(l_cnt)
    ]

    def read_struct(si: int) -> dict[str, Any]:
        _stype, doff, fcnt = struct.unpack_from("<III", data, s_off + si * 12)
        fidxs = [doff] if fcnt == 1 else list(struct.unpack_from(f"<{fcnt}I", data, fi_off + doff))
        obj: dict[str, Any] = {}
        for fi in fidxs:
            ft, li, val = struct.unpack_from("<III", data, f_off + fi * 12)
            lbl = labels[li]
            if ft == 8:
                obj[lbl] = struct.unpack("<f", struct.pack("<I", val))[0]
            elif ft == 10:
                slen = struct.unpack_from("<I", data, fd_off + val)[0]
                obj[lbl] = data[fd_off + val + 4 : fd_off + val + 4 + slen].decode("ascii", "ignore")
            elif ft == 11:
                slen = data[fd_off + val]
                obj[lbl] = data[fd_off + val + 1 : fd_off + val + 1 + slen].decode("ascii", "ignore")
            elif ft == 15:
                lcnt = struct.unpack_from("<I", data, li_off + val)[0]
                sidxs = struct.unpack_from(f"<{lcnt}I", data, li_off + val + 4)
                obj[lbl] = [read_struct(x) for x in sidxs]
            elif ft in (0, 1, 2, 3, 4, 5):
                obj[lbl] = val
        return obj

    return read_struct(0)


def _quat_mul(a: tuple[float, float, float, float], b: tuple[float, float, float, float]) -> tuple[float, float, float, float]:
    aw, ax, ay, az = a
    bw, bx, by, bz = b
    return (
        aw * bw - ax * bx - ay * by - az * bz,
        aw * bx + ax * bw + ay * bz - az * by,
        aw * by - ax * bz + ay * bw + az * bx,
        aw * bz + ax * by - ay * bx + az * bw,
    )


def _quat_rot(q: tuple[float, float, float, float], v: tuple[float, float, float]) -> tuple[float, float, float]:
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


def _parse_mdl_world_tris(mdl_bytes: bytes, room_origin: tuple[float, float, float]) -> list[tuple[tuple[float, float, float], tuple[float, float, float], tuple[float, float, float]]]:
    data = mdl_bytes[12:]
    is_k2 = struct.unpack_from("<I", data, 0)[0] != 0x413670
    root_off = struct.unpack_from("<I", data, 40)[0]
    ox, oy, oz = room_origin
    out: list[tuple[tuple[float, float, float], tuple[float, float, float], tuple[float, float, float]]] = []

    def walk(off: int, pp: tuple[float, float, float], pq: tuple[float, float, float, float]) -> None:
        flags, _, _ = struct.unpack_from("<HHH", data, off)
        pos = struct.unpack_from("<3f", data, off + 16)
        quat = struct.unpack_from("<4f", data, off + 28)
        ch_off, ch_cnt = struct.unpack_from("<II", data, off + 44)
        rp = _quat_rot(pq, pos)
        wp = (pp[0] + rp[0], pp[1] + rp[1], pp[2] + rp[2])
        wq = _quat_mul(pq, quat)
        if flags & 0x20:
            m = off + 80
            fa, fc = struct.unpack_from("<II", data, m + 8)
            vc = struct.unpack_from("<H", data, m + 304)[0]
            rf = data[m + 313]
            va = struct.unpack_from("<I", data, m + (336 if is_k2 else 328))[0]
            if rf:
                verts: list[tuple[float, float, float]] = []
                for vi in range(vc):
                    rv = _quat_rot(wq, struct.unpack_from("<3f", data, va + vi * 12))
                    verts.append((rv[0] + wp[0] + ox, rv[1] + wp[1] + oy, rv[2] + wp[2] + oz))
                for fi in range(fc):
                    i0, i1, i2 = struct.unpack_from("<3H", data, fa + fi * 32 + 26)
                    if i0 < vc and i1 < vc and i2 < vc:
                        out.append((verts[i0], verts[i1], verts[i2]))
        for ci in range(ch_cnt):
            walk(struct.unpack_from("<I", data, ch_off + ci * 4)[0], wp, wq)

    walk(root_off, (0.0, 0.0, 0.0), (1.0, 0.0, 0.0, 0.0))
    return out


def _parse_wok_world(data: bytes) -> list[tuple[tuple[float, float, float], tuple[float, float, float], tuple[float, float, float], int]]:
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


def _read_glb_bounds(glb_path: Path) -> tuple[tuple[float, float, float], tuple[float, float, float]] | None:
    if not glb_path.is_file():
        return None
    raw = glb_path.read_bytes()
    if raw[:4] != b"glTF":
        return None
    jlen = struct.unpack("<I", raw[12:16])[0]
    g = json.loads(raw[20 : 20 + jlen].decode("utf-8"))
    mn = [1e9, 1e9, 1e9]
    mx = [-1e9, -1e9, -1e9]
    for mesh in g.get("meshes", []):
        for prim in mesh.get("primitives", []):
            pi = prim.get("attributes", {}).get("POSITION")
            if pi is None:
                continue
            acc = g["accessors"][pi]
            if "min" in acc and "max" in acc:
                for k in range(3):
                    mn[k] = min(mn[k], float(acc["min"][k]))
                    mx[k] = max(mx[k], float(acc["max"][k]))
    if mn[0] > mx[0]:
        return None
    return (mn[0], mn[1], mn[2]), (mx[0], mx[1], mx[2])


def _min_dist_obb_to_mdl_tris(
    cx: float,
    cy: float,
    z0: float,
    z1: float,
    hx: float,
    hy: float,
    yaw_rad: float,
    tris: list[tuple[tuple[float, float, float], tuple[float, float, float], tuple[float, float, float]]],
) -> float:
    """Computes minimum 3D clearance from a yawed world OBB to all rendered .mdl triangles above floor."""
    ca = math.cos(-yaw_rad)
    sa = math.sin(-yaw_rad)
    # World AABB of OBB for fast broadphase rejection
    whx = abs(math.cos(yaw_rad)) * hx + abs(math.sin(yaw_rad)) * hy
    why = abs(math.sin(yaw_rad)) * hx + abs(math.cos(yaw_rad)) * hy
    wx0, wx1 = cx - whx, cx + whx
    wy0, wy1 = cy - why, cy + why

    best = 1e9
    for a, b, c in tris:
        tz0 = min(a[2], b[2], c[2])
        tz1 = max(a[2], b[2], c[2])
        # Ignore flat floor triangles strictly below z0+0.04m and far ceiling triangles
        if tz1 <= z0 + 0.04 or tz0 >= z1 + 0.60:
            continue
        tx0 = min(a[0], b[0], c[0])
        tx1 = max(a[0], b[0], c[0])
        ty0 = min(a[1], b[1], c[1])
        ty1 = max(a[1], b[1], c[1])
        dx = max(0.0, wx0 - tx1, tx0 - wx1)
        dy = max(0.0, wy0 - ty1, ty0 - wy1)
        dz = max(0.0, z0 - tz1, tz0 - z1)
        lb = math.sqrt(dx * dx + dy * dy + dz * dz)
        if lb >= best:
            continue
        # Dense barycentric sampling (21 points per triangle) transformed into OBB-local frame
        for u_i in range(6):
            u = u_i / 5.0
            for v_i in range(6 - u_i):
                v = v_i / 5.0
                w = 1.0 - u - v
                px = u * a[0] + v * b[0] + w * c[0]
                py = u * a[1] + v * b[1] + w * c[1]
                pz = u * a[2] + v * b[2] + w * c[2]
                if pz <= z0 + 0.04:
                    continue
                rx = px - cx
                ry = py - cy
                lx = rx * ca - ry * sa
                ly = rx * sa + ry * ca
                ddx = max(0.0, abs(lx) - hx)
                ddy = max(0.0, abs(ly) - hy)
                ddz = max(0.0, z0 - pz, pz - z1)
                d = math.sqrt(ddx * ddx + ddy * ddy + ddz * ddz)
                if d < best:
                    best = d
                    if best <= 1e-4:
                        return 0.0
    return best


def _load_retail_152har(kotor_dir: Path) -> tuple[dict[str, tuple[float, float, float]], dict[str, list], dict[str, list], dict[str, list[tuple[str, str, float, float]]]]:
    bifs, idx = _load_chitin_152har(kotor_dir)
    lyt = _get_bif(bifs, idx, "152har", 3000).decode("ascii", "ignore")
    origins: dict[str, tuple[float, float, float]] = {}
    for line in lyt.splitlines():
        parts = line.strip().split()
        if len(parts) == 4 and parts[0].lower().startswith("152har"):
            origins[parts[0].lower()] = (float(parts[1]), float(parts[2]), float(parts[3]))

    rim_main = _read_rim(kotor_dir / "Modules" / "152HAR.rim")
    git = _parse_gff(rim_main[("152har", 2023)])

    suite_bounds = {
        "152har23": (4.5, 18.0, 5.0, 21.5),
        "152har25": (26.0, 39.5, 5.0, 21.5),
        "152har17": (4.5, 18.0, 25.0, 41.5),
        "152har24": (26.0, 39.5, 25.0, 41.5),
    }
    git_objs: dict[str, list[tuple[str, str, float, float]]] = {rm: [] for rm in suite_bounds}
    for lk, kind in (
        ("Door List", "door"),
        ("Placeable List", "placeable"),
        ("WaypointList", "waypoint"),
    ):
        for item in git.get(lk, []):
            x = float(item.get("X", item.get("XPosition", 0.0)))
            y = float(item.get("Y", item.get("YPosition", 0.0)))
            name = item.get("Tag") or item.get("TemplateResRef") or kind
            for rm, (x0, x1, y0, y1) in suite_bounds.items():
                if x0 <= x <= x1 and y0 <= y <= y1:
                    git_objs[rm].append((kind, str(name), x, y))

    woks = {rm: _parse_wok_world(_get_bif(bifs, idx, rm, 2016)) for rm in suite_bounds}
    mdls = {rm: _parse_mdl_world_tris(_get_bif(bifs, idx, rm, 2002), origins[rm]) for rm in suite_bounds}
    return origins, woks, mdls, git_objs


def resolve_floor_offsets(
    kotor_dir: Path,
    pack_dir: Path | None = None,
    strict_check: bool = True,
) -> tuple[int, list[tuple[SuitePlacement, tuple[float, float, float]]]]:
    """
    Validates EVERY 152har VIP Suite placement against actual retail .mdl triangles, .wok walkmesh,
    and .git doors/footlockers/waypoints. Returns (exit_code, [(placement, (dx, dy, dz)), ...]).
    """
    origins, woks, mdls, git_objs = _load_retail_152har(kotor_dir)
    placements = get_suite_placements()
    models_dir = (pack_dir / "models") if pack_dir else (REPO_ROOT / "pack" / "models")

    # Cache actual GLB bounding extents when GLBs already exist on disk
    glb_extents: dict[str, tuple[float, float, float, float, float, float]] = {}
    for stem in {p.resref for p in placements}:
        b = _read_glb_bounds(models_dir / f"{stem}.glb")
        if b is not None:
            glb_extents[stem] = (b[0][0], b[0][1], b[0][2], b[1][0], b[1][1], b[1][2])

    errors: list[str] = []
    resolved: list[tuple[SuitePlacement, tuple[float, float, float]]] = []
    per_room_solid: dict[str, list[tuple[str, float, float, float, float]]] = {rm: [] for rm in origins}

    print("=== 152har Diplomat Suites -- Exact Retail .MDL + .WOK + .GIT Clearance Audit ===")
    for p in placements:
        ox, oy, oz = origins[p.room]
        wx = ox + p.dx
        wy = oy + p.dy
        yaw_rad = math.radians(p.yaw_deg)
        ca, sa = math.cos(yaw_rad), math.sin(yaw_rad)

        if p.resref in glb_extents:
            bmn_x, bmn_y, bmn_z, bmx_x, bmx_y, bmx_z = glb_extents[p.resref]
            lx_c = 0.5 * (bmn_x + bmx_x)
            ly_c = 0.5 * (bmn_y + bmx_y)
            hx = 0.5 * (bmx_x - bmn_x)
            hy = 0.5 * (bmx_y - bmn_y)
            h_tot = bmx_z - bmn_z
            src_tag = "GLB"
        else:
            lx_c, ly_c = 0.0, 0.0
            hx, hy, h_tot = p.spec_hx, p.spec_hy, p.spec_h
            src_tag = "SPEC"

        # World center of the prop OBB
        obb_cx = wx + lx_c * ca - ly_c * sa
        obb_cy = wy + lx_c * sa + ly_c * ca

        # Check WOK walkability & flatness at center + 4 OBB corners
        sample_local = [(0.0, 0.0), (-hx, -hy), (hx, -hy), (hx, hy), (-hx, hy)]
        zs: list[float] = []
        walk_ok = True
        for slx, sly in sample_local:
            sx = obb_cx + slx * ca - sly * sa
            sy = obb_cy + slx * sa + sly * ca
            q = _wok_query(woks[p.room], sx, sy)
            if q is None or not q[1]:
                walk_ok = False
            if q is not None:
                zs.append(q[0])

        floor_z = zs[0] if zs else -0.0367
        zspan = (max(zs) - min(zs)) if zs else 99.0
        dz = floor_z - oz
        # Floor contact delta is <= 0.001 m by construction; verify uniform floor under whole footprint
        if not walk_ok:
            errors.append(f"[{p.room}] {p.resref} at ({p.dx:+.2f},{p.dy:+.2f}) has non-walkable footprint corner!")
        if zspan > 0.025:
            errors.append(f"[{p.room}] {p.resref} spans uneven floor step (zspan={zspan:.3f}m > 0.025m)!")

        # Check actual .MDL solid triangle clearance!
        mdl_clear = _min_dist_obb_to_mdl_tris(
            obb_cx, obb_cy, floor_z, floor_z + h_tot, hx, hy, yaw_rad, mdls[p.room]
        )
        if mdl_clear < 0.08:
            errors.append(
                f"[{p.room}] {p.resref} at ({p.dx:+.2f},{p.dy:+.2f}) violates 0.08m MDL wall clearance "
                f"(actual={mdl_clear:.3f}m)!"
            )

        # Check retail .GIT doors / footlockers / waypoints clearance
        min_git_d = 99.0
        min_git_label = "none"
        for gkind, gname, gx, gy in git_objs[p.room]:
            # Distance from point (gx, gy) to prop OBB in 2D
            rx, ry = gx - obb_cx, gy - obb_cy
            plx = rx * math.cos(-yaw_rad) - ry * math.sin(-yaw_rad)
            ply = rx * math.sin(-yaw_rad) + ry * math.cos(-yaw_rad)
            # For holodesk, check solid desk+luggage colliders against waypoints/lockers (carpet is walkable)
            if p.resref == "pr_har152_vip_holodesk":
                d = 99.0
                for c_x, c_y, c_hx, c_hy, _cy, _z0, _z1 in p.colliders:
                    d = min(d, math.hypot(max(0.0, abs(plx - c_x) - c_hx), max(0.0, abs(ply - c_y) - c_hy)))
            else:
                d = math.hypot(max(0.0, abs(plx) - hx), max(0.0, abs(ply) - hy))
            if d < min_git_d:
                min_git_d = d
                min_git_label = f"{gkind}:{gname}"
            req = 1.20 if gkind == "door" else (0.75 if gkind == "waypoint" else 0.70)
            if d < req:
                errors.append(
                    f"[{p.room}] {p.resref} too close to retail {gkind} '{gname}' "
                    f"(dist={d:.2f}m < {req:.2f}m)!"
                )

        # Check pairwise clearance among props in same room
        whx = abs(ca) * hx + abs(sa) * hy
        why = abs(sa) * hx + abs(ca) * hy
        for o_name, ox0, oy0, ohx, ohy in per_room_solid[p.room]:
            dx_sep = max(0.0, abs(obb_cx - ox0) - (whx + ohx))
            dy_sep = max(0.0, abs(obb_cy - oy0) - (why + ohy))
            sep = math.hypot(dx_sep, dy_sep)
            if sep < 0.35:
                errors.append(
                    f"[{p.room}] {p.resref} collides/crowds {o_name} (sep={sep:.2f}m < 0.35m)!"
                )
        per_room_solid[p.room].append((p.resref, obb_cx, obb_cy, whx, why))

        status = "OK" if (walk_ok and zspan <= 0.025 and mdl_clear >= 0.08) else "FAIL"
        print(
            f"  [{status:4s}] {p.room} {p.resref:24s} [{src_tag:4s}] "
            f"off=({p.dx:+6.2f},{p.dy:+6.2f},{dz:+6.3f}) yaw={p.yaw_deg:+6.1f} "
            f"zspan={zspan:.3f}m mdl_clr={mdl_clear:.3f}m git_clr={min_git_d:.2f}m({min_git_label})"
        )
        resolved.append((p, (round(p.dx, 4), round(p.dy, 4), round(dz, 4))))

    if errors:
        print(f"\n[FAIL] {len(errors)} clearance violation(s) detected:")
        for err in errors:
            print(f"  - {err}")
        return (1 if strict_check else 0), resolved

    print(f"\n[PASS] All {len(resolved)} placements across 4 VIP Suites verified: 0 MDL clips, 0 WOK blocks, >= 0.08m wall clearance!")
    return 0, resolved


def emit_toml_text(resolved: list[tuple[SuitePlacement, tuple[float, float, float]]]) -> str:
    lines: list[str] = [
        "# Project Redemption -- Wave 7B Track 11: Harbinger Diplomat / VIP Suites (152har)",
        "# \"Wasteland of Luxury\" Declarative [[room_replacements]] Fragment",
        "# Generated deterministically by tools/assets/build_harbinger_diplomat_suites.py --emit-toml",
        "# Pure 7-bit ASCII. Offsets are exact room-relative (world_pos - room_origin) with <= 0.001m floor contact.",
        "# Zero .mdl wall/pillar/bunk clipping (>= 0.08m clearance verified against retail 152har*.mdl & *.wok).",
        "",
    ]
    cur_room = ""
    for p, (dx, dy, dz) in resolved:
        if p.room != cur_room:
            cur_room = p.room
            lines.append(f"# --- Room {cur_room} ---")
        lines.append(f"# {p.label}")
        lines.append("[[room_replacements]]")
        lines.append(f'resref = "{p.resref}"')
        lines.append(f'file = "models/{p.resref}.glb"')
        lines.append('modules = ["152har"]')
        lines.append(f'room = "{p.room}"')
        lines.append("hide_nodes = []")
        lines.append(f"offset = [{dx:.4f}, {dy:.4f}, {dz:.4f}]")
        lines.append(f"yaw_deg = {p.yaw_deg:.1f}")
        if not p.colliders:
            lines.append("colliders = []")
        else:
            c_strs = [
                "[" + ", ".join(f"{v:.3f}" for v in box) + "]"
                for box in p.colliders
            ]
            lines.append("colliders = [" + ", ".join(c_strs) + "]")
        lines.append("")
    return "\n".join(lines)


# ---------------------------------------------------------------------------
# Procedural Clean-Room 3951 BBY Luxury PBR Material & BMesh Builders (Blender 4.5)
# ---------------------------------------------------------------------------

def build_all_glbs(pack_dir: Path, only_stems: set[str] | None = None) -> None:
    if str(ASSETS_DIR) not in sys.path:
        sys.path.insert(0, str(ASSETS_DIR))

    import bmesh
    import bpy
    from mathutils import Euler, Matrix, Vector

    from build_env_pbr_lib import (
        add_beveled_box,
        add_cushion_box,
        add_cylinder,
        add_hollow_box,
        add_lathe,
        add_octa_prism,
        add_tapered_box,
        add_torus_ring,
        add_tube_between,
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

    # Force CPU-only Cycles config per headless Blender 4.5 hygiene rules
    try:
        bpy.context.scene.render.engine = "CYCLES"
        bpy.context.scene.cycles.device = "CPU"
        cprefs = bpy.context.preferences.addons["cycles"].preferences
        cprefs.compute_device_type = "NONE"
    except Exception:
        pass

    # --- Procedural Luxury Texture Specs (Pure NumPy, Bloom-Safe <= 0.70 sRGB, Canon Aurebesh ONLY) ---
    def make_material_specs() -> dict[str, dict[str, Any]]:
        specs: dict[str, dict[str, Any]] = {}

        # 1. Corellian Mahogany / Dark Varnished Rosewood (512px)
        S = 512
        yy, xx = np.mgrid[0:S, 0:S].astype(np.float32) / S
        n_fine = fbm(S, S, 101, 5)
        n_med = fbm(S, S, 107, 4)
        grain_wave = np.sin((xx * 26.0 + n_med * 3.8 + np.sin(yy * 6.0) * 0.6) * math.pi) * 0.5 + 0.5
        grain_str = brushed_noise(S, S, 113, horiz=False)
        wood_v = 0.52 * grain_wave + 0.34 * grain_str + 0.14 * n_fine
        # Subtle cabinet panel miter frame + crevice dust
        border = np.clip(
            ((xx < 0.03) | (xx > 0.97) | (yy < 0.03) | (yy > 0.97)).astype(np.float32),
            0.0,
            1.0,
        )
        dust = np.clip((n_med - 0.58) * 2.2, 0.0, 1.0) * 0.22
        mah_rgb = np.stack([
            0.19 + 0.13 * wood_v - 0.06 * border + 0.12 * dust,
            0.085 + 0.065 * wood_v - 0.03 * border + 0.10 * dust,
            0.055 + 0.040 * wood_v - 0.02 * border + 0.08 * dust,
        ], axis=-1)
        mah_h = np.clip(0.50 + 0.18 * wood_v - 0.22 * border, 0.0, 1.0)
        mah_orm = np.stack([
            np.clip(0.95 - 0.28 * border - 0.10 * dust, 0.50, 1.0),
            np.clip(0.32 + 0.14 * (1.0 - wood_v) + 0.24 * dust, 0.22, 0.78),
            np.zeros((S, S), dtype=np.float32),
        ], axis=-1)
        specs["mahogany"] = dict(
            albedo=np.clip(mah_rgb, 0.0, 1.0),
            normal=height_to_normal(mah_h, 2.2),
            orm=mah_orm,
        )

        # 2. Tufted Senatorial Burgundy Leather / Velvet (512px)
        # Diamond-quilted pillowing relief + subtle worn sheen
        gx = (xx * 6.0) % 1.0 - 0.5
        gy = (yy * 6.0) % 1.0 - 0.5
        # Rotated diamond lattice distance to tuft button centers
        u_d = np.abs(gx + gy)
        v_d = np.abs(gx - gy)
        d_btn = np.minimum(np.sqrt(gx * gx + gy * gy), np.sqrt((np.abs(gx) - 0.5) ** 2 + (np.abs(gy) - 0.5) ** 2))
        tuft_h = np.clip(1.0 - np.exp(-d_btn * 5.2), 0.0, 1.0)
        crease = np.clip(1.0 - np.minimum(np.abs(u_d - 0.5), np.abs(v_d - 0.5)) * 18.0, 0.0, 1.0)
        leather_h = np.clip(0.18 + 0.68 * tuft_h - 0.20 * crease + 0.10 * n_fine, 0.0, 1.0)
        wear = np.clip((tuft_h - 0.45) * 1.4, 0.0, 1.0) * (0.65 + 0.35 * n_med)
        bv_rgb = np.stack([
            0.27 + 0.13 * wear - 0.10 * crease + 0.04 * n_fine,
            0.055 + 0.040 * wear - 0.03 * crease + 0.02 * n_fine,
            0.075 + 0.045 * wear - 0.03 * crease + 0.02 * n_fine,
        ], axis=-1)
        bv_orm = np.stack([
            np.clip(0.45 + 0.52 * tuft_h - 0.18 * crease, 0.32, 1.0),
            np.clip(0.72 - 0.18 * wear + 0.14 * crease, 0.42, 0.90),
            np.zeros((S, S), dtype=np.float32),
        ], axis=-1)
        specs["burgundy_velvet"] = dict(
            albedo=np.clip(bv_rgb, 0.0, 1.0),
            normal=height_to_normal(leather_h, 3.0),
            orm=bv_orm,
        )

        # 3. Burgundy & Tarnished-Gold Jacquard Wall Damask Fabric (512px)
        dx_f = np.abs(((xx * 8.0) % 1.0) - 0.5)
        dy_f = np.abs(((yy * 8.0) % 1.0) - 0.5)
        diamond_ring = np.clip(1.0 - np.abs((dx_f + dy_f) - 0.36) * 24.0, 0.0, 1.0)
        inner_motif = np.clip(1.0 - np.abs((dx_f + dy_f) - 0.18) * 32.0, 0.0, 1.0)
        weave = (np.sin(xx * S * 0.65) * np.sin(yy * S * 0.65)) * 0.5 + 0.5
        gold_pat = np.clip(diamond_ring * 0.85 + inner_motif * 0.65, 0.0, 1.0)
        dust_w = np.clip((n_med - 0.55) * 2.0, 0.0, 1.0) * 0.16
        jq_r = 0.25 * (1.0 - gold_pat) + 0.56 * gold_pat + 0.05 * weave + 0.09 * dust_w
        jq_g = 0.065 * (1.0 - gold_pat) + 0.44 * gold_pat + 0.03 * weave + 0.08 * dust_w
        jq_b = 0.085 * (1.0 - gold_pat) + 0.21 * gold_pat + 0.03 * weave + 0.07 * dust_w
        jq_h = np.clip(0.45 + 0.22 * gold_pat + 0.10 * weave + 0.08 * n_fine, 0.0, 1.0)
        jq_orm = np.stack([
            np.clip(0.86 + 0.12 * n_fine - 0.10 * dust_w, 0.55, 1.0),
            np.clip(0.82 - 0.30 * gold_pat + 0.10 * dust_w, 0.42, 0.94),
            np.clip(0.02 + 0.42 * gold_pat, 0.0, 0.55),
        ], axis=-1)
        specs["jacquard_wall"] = dict(
            albedo=np.clip(np.stack([jq_r, jq_g, jq_b], axis=-1), 0.0, 1.0),
            normal=height_to_normal(jq_h, 2.0),
            orm=jq_orm,
        )

        # 4. Quilted Ivory-Cream Silk Bedding / Linen (512px POT)
        S3 = 512
        y3, x3 = np.mgrid[0:S3, 0:S3].astype(np.float32) / S3
        n3 = fbm(S3, S3, 131, 4)
        q_u = np.abs(((x3 * 10.0 + y3 * 10.0) % 1.0) - 0.5)
        q_v = np.abs(((x3 * 10.0 - y3 * 10.0) % 1.0) - 0.5)
        stitch = np.clip(1.0 - np.minimum(q_u, q_v) * 26.0, 0.0, 1.0)
        puff = np.clip(np.minimum(q_u, q_v) * 2.2, 0.0, 1.0)
        iv_h = np.clip(0.45 + 0.25 * puff - 0.20 * stitch + 0.10 * n3, 0.0, 1.0)
        iv_rgb = np.stack([
            0.70 + 0.07 * puff - 0.06 * stitch - 0.06 * (1.0 - n3),
            0.65 + 0.07 * puff - 0.06 * stitch - 0.06 * (1.0 - n3),
            0.57 + 0.06 * puff - 0.05 * stitch - 0.06 * (1.0 - n3),
        ], axis=-1)
        iv_orm = np.stack([
            np.clip(0.94 - 0.22 * stitch, 0.60, 1.0),
            np.clip(0.76 + 0.14 * (1.0 - n3), 0.64, 0.94),
            np.zeros((S3, S3), dtype=np.float32),
        ], axis=-1)
        specs["ivory_linen"] = dict(
            albedo=np.clip(iv_rgb, 0.0, 1.0),
            normal=height_to_normal(iv_h, 1.9),
            orm=iv_orm,
        )

        # 5. Soft Folded Burgundy Blanket Wool/Silk (384px)
        w3 = fbm(S3, S3, 149, 5)
        br3 = brushed_noise(S3, S3, 151, horiz=True)
        # Gold braided border trim along top/bottom V strips
        trim_gold = ((y3 < 0.08) | (y3 > 0.92)).astype(np.float32)
        bl_r = (0.34 + 0.09 * w3 + 0.04 * br3) * (1.0 - trim_gold) + 0.60 * trim_gold
        bl_g = (0.07 + 0.03 * w3 + 0.02 * br3) * (1.0 - trim_gold) + 0.46 * trim_gold
        bl_b = (0.09 + 0.03 * w3 + 0.02 * br3) * (1.0 - trim_gold) + 0.20 * trim_gold
        bl_orm = np.stack([
            np.clip(0.84 + 0.14 * w3, 0.58, 1.0),
            np.clip(0.84 - 0.34 * trim_gold - 0.08 * br3, 0.42, 0.94),
            np.clip(0.0 + 0.45 * trim_gold, 0.0, 0.55),
        ], axis=-1)
        specs["burgundy_blanket"] = dict(
            albedo=np.clip(np.stack([bl_r, bl_g, bl_b], axis=-1), 0.0, 1.0),
            normal=height_to_normal(np.clip(0.50 + 0.18 * w3 + 0.14 * br3 + 0.12 * trim_gold, 0.0, 1.0), 1.8),
            orm=bl_orm,
        )

        # 6. Brushed & Tarnished Senatorial Brass (256px)
        S2 = 256
        nb = fbm(S2, S2, 163, 4)
        bb = brushed_noise(S2, S2, 167, horiz=True)
        tarn = np.clip((nb - 0.58) * 2.4, 0.0, 1.0)
        brs_rgb = np.stack([
            0.74 + 0.10 * bb - 0.18 * tarn,
            0.57 + 0.09 * bb - 0.16 * tarn,
            0.28 + 0.06 * bb - 0.09 * tarn,
        ], axis=-1)
        brs_orm = np.stack([
            np.clip(0.90 - 0.18 * tarn, 0.55, 1.0),
            np.clip(0.22 + 0.18 * (1.0 - bb) + 0.24 * tarn, 0.14, 0.65),
            np.clip(0.90 - 0.16 * tarn, 0.65, 0.96),
        ], axis=-1)
        specs["senate_brass"] = dict(
            albedo=np.clip(brs_rgb, 0.0, 1.0),
            normal=height_to_normal(np.clip(0.5 + 0.14 * bb + 0.08 * nb, 0.0, 1.0), 1.6),
            orm=brs_orm,
        )

        # 7. Cast Dark Architectural Bronze (256px)
        nd = fbm(S2, S2, 173, 4)
        bd = brushed_noise(S2, S2, 179, horiz=True)
        dz_rgb = np.stack([
            0.22 + 0.07 * bd + 0.05 * nd,
            0.17 + 0.06 * bd + 0.04 * nd,
            0.13 + 0.05 * bd + 0.04 * nd,
        ], axis=-1)
        dz_orm = np.stack([
            np.clip(0.86 + 0.12 * nd, 0.55, 1.0),
            np.clip(0.36 + 0.20 * (1.0 - bd), 0.22, 0.72),
            np.full((S2, S2), 0.84, dtype=np.float32),
        ], axis=-1)
        specs["bronze_dark"] = dict(
            albedo=np.clip(dz_rgb, 0.0, 1.0),
            normal=height_to_normal(np.clip(0.5 + 0.14 * bd + 0.10 * nd, 0.0, 1.0), 1.8),
            orm=dz_orm,
        )

        # 8. Cold Naval Gunmetal Steel (for military contrast brackets, hypospray & datapad rims, 256px)
        ns = fbm(S2, S2, 181, 4)
        bs = brushed_noise(S2, S2, 191, horiz=True)
        st_rgb = np.stack([
            0.34 + 0.11 * bs + 0.05 * ns,
            0.37 + 0.11 * bs + 0.05 * ns,
            0.42 + 0.12 * bs + 0.05 * ns,
        ], axis=-1)
        st_orm = np.stack([
            np.clip(0.88 + 0.10 * ns, 0.55, 1.0),
            np.clip(0.30 + 0.18 * (1.0 - bs), 0.18, 0.65),
            np.full((S2, S2), 0.86, dtype=np.float32),
        ], axis=-1)
        specs["naval_steel"] = dict(
            albedo=np.clip(st_rgb, 0.0, 1.0),
            normal=height_to_normal(np.clip(0.5 + 0.14 * bs + 0.08 * ns, 0.0, 1.0), 1.8),
            orm=st_orm,
        )

        # 9. Bloom-Safe Warm Dim Recessed Amber Sconce Glass (<= 0.68 sRGB! 256px)
        y2, x2 = np.mgrid[0:S2, 0:S2].astype(np.float32) / S2
        ribs = np.sin(x2 * 18.0 * math.pi) * 0.5 + 0.5
        glow_env = np.clip(1.0 - ((y2 - 0.5) * 1.4) ** 2 - ((x2 - 0.5) * 1.2) ** 2, 0.35, 1.0)
        sc_rgb = np.stack([
            0.66 * glow_env * (0.86 + 0.14 * ribs),
            0.47 * glow_env * (0.86 + 0.14 * ribs),
            0.20 * glow_env * (0.86 + 0.14 * ribs),
        ], axis=-1)
        specs["sconce_amber"] = dict(
            albedo=np.clip(sc_rgb, 0.0, 0.68),
            normal=height_to_normal(ribs, 1.2),
            emissive=np.clip(sc_rgb, 0.0, 0.68),
            emissive_strength=0.70,
            roughness=0.28,
            metallic=0.05,
        )

        # 10. Sedation Hypospray Pale-Teal Medical Vial (<= 0.48 sRGB, emissiveFactor <= 0.68, 256px POT)
        meniscus = np.clip((0.68 - y2) * 12.0, 0.0, 1.0)
        sv_rgb = np.stack([
            0.16 + 0.10 * meniscus,
            0.34 + 0.14 * meniscus,
            0.32 + 0.14 * meniscus,
        ], axis=-1)
        sv_em = np.stack([
            0.10 * meniscus,
            0.44 * meniscus,
            0.40 * meniscus,
        ], axis=-1)
        specs["sedation_vial"] = dict(
            albedo=np.clip(sv_rgb, 0.0, 0.60),
            emissive=np.clip(sv_em, 0.0, 0.48),
            emissive_strength=0.68,
            roughness=0.12,
            metallic=0.08,
        )

        # 11. Smoked Dark-Burgundy Crystal Carafe / Goblet Glass (256px)
        cr_rgb = np.stack([
            0.30 + 0.08 * bs,
            0.12 + 0.05 * bs,
            0.14 + 0.06 * bs,
        ], axis=-1)
        specs["crystal_carafe"] = dict(
            albedo=np.clip(cr_rgb, 0.0, 1.0),
            roughness=0.10,
            metallic=0.22,
        )

        # 12. Spilled Dark-Garnet Corellian Wine Stain (256px)
        r_w = np.sqrt((x2 - 0.5) ** 2 + (y2 - 0.5) ** 2) * 2.0
        ring_dark = np.clip(1.0 - np.abs(r_w - 0.78) * 6.0, 0.0, 1.0)
        wn_rgb = np.stack([
            0.19 - 0.08 * ring_dark + 0.04 * ns,
            0.025 - 0.01 * ring_dark + 0.01 * ns,
            0.045 - 0.015 * ring_dark + 0.01 * ns,
        ], axis=-1)
        wn_orm = np.stack([
            np.full((S2, S2), 0.90, dtype=np.float32),
            np.clip(0.10 + 0.38 * ring_dark, 0.08, 0.58),
            np.zeros((S2, S2), dtype=np.float32),
        ], axis=-1)
        specs["wine_spill"] = dict(
            albedo=np.clip(wn_rgb, 0.0, 1.0),
            orm=wn_orm,
        )

        # 13. Canon Aurebesh Senate Briefing Datapad Screen (<= 0.58 sRGB, ZERO English! 384px)
        pad_g = np.zeros((S3, S3), dtype=np.float32)
        pad_g = np.maximum(pad_g, render_aurebesh_text(S3, S3, "SENATE", 0.12, 0.88, 0.72, 0.88, stroke=0.008))
        pad_g = np.maximum(pad_g, render_aurebesh_text(S3, S3, "ENVOY", 0.12, 0.78, 0.48, 0.62, stroke=0.007))
        pad_g = np.maximum(pad_g, render_aurebesh_text(S3, S3, "HARBINGER", 0.12, 0.88, 0.24, 0.38, stroke=0.006))
        # Subtle divider bar
        bar_p = ((np.abs(y3 - 0.67) < 0.008) & (x3 > 0.10) & (x3 < 0.90)).astype(np.float32)
        pad_m = np.clip(pad_g + bar_p * 0.7, 0.0, 1.0)
        pad_rgb = np.stack([
            0.05 + 0.22 * pad_m,
            0.09 + 0.44 * pad_m,
            0.12 + 0.46 * pad_m,
        ], axis=-1)
        pad_em = np.stack([
            0.18 * pad_m,
            0.46 * pad_m,
            0.54 * pad_m,
        ], axis=-1)
        specs["aurebesh_datapad"] = dict(
            albedo=np.clip(pad_rgb, 0.0, 0.62),
            emissive=np.clip(pad_em, 0.0, 0.58),
            emissive_strength=0.70,
            roughness=0.18,
            metallic=0.05,
        )

        # 14. Dimmed Canon Aurebesh Senate Holo-Plaque (<= 0.70 sRGB, ZERO English! 512px)
        holo_g = np.zeros((S, S), dtype=np.float32)
        holo_g = np.maximum(holo_g, render_aurebesh_text(S, S, "REPUBLIC", 0.12, 0.88, 0.74, 0.87, stroke=0.007))
        holo_g = np.maximum(holo_g, render_aurebesh_text(S, S, "SENATE", 0.18, 0.82, 0.55, 0.67, stroke=0.007))
        holo_g = np.maximum(holo_g, render_aurebesh_text(S, S, "ENVOY", 0.20, 0.80, 0.16, 0.27, stroke=0.007))
        # Geometric Republic Diplomatic Seal ring in center-mid (no English!)
        rr_h = np.sqrt((xx - 0.5) ** 2 + (yy - 0.41) ** 2)
        ang_h = np.arctan2(yy - 0.41, xx - 0.5)
        seal_ring = np.clip(1.0 - np.abs(rr_h - 0.105) * 85.0, 0.0, 1.0)
        seal_spokes = (
            (rr_h > 0.032)
            & (rr_h < 0.102)
            & (np.abs(np.sin(ang_h * 4.0)) < 0.14)
        ).astype(np.float32) * 0.85
        frame_h = (
            ((np.abs(xx - 0.06) < 0.010) | (np.abs(xx - 0.94) < 0.010)) & (yy > 0.07) & (yy < 0.93)
            | ((np.abs(yy - 0.07) < 0.010) | (np.abs(yy - 0.93) < 0.010)) & (xx > 0.06) & (xx < 0.94)
        ).astype(np.float32)
        scan = 0.84 + 0.16 * np.sin(yy * 140.0 * math.pi)
        holo_m = np.clip(holo_g + seal_ring + seal_spokes + frame_h * 0.85, 0.0, 1.0) * scan
        # Muted cyan-gold Senate holographic palette capped strictly <= 0.70 sRGB!
        holo_bg = 0.12 * scan
        holo_rgb = np.stack([
            0.08 * holo_bg + 0.34 * holo_m,
            0.22 * holo_bg + 0.62 * holo_m,
            0.28 * holo_bg + 0.68 * holo_m,
        ], axis=-1)
        holo_em = np.stack([
            0.04 * holo_bg + 0.30 * holo_m,
            0.14 * holo_bg + 0.60 * holo_m,
            0.18 * holo_bg + 0.68 * holo_m,
        ], axis=-1)
        specs["aurebesh_holo"] = dict(
            albedo=np.clip(holo_rgb, 0.0, 0.70),
            emissive=np.clip(holo_em, 0.0, 0.70),
            emissive_strength=0.70,
            roughness=0.16,
            metallic=0.05,
        )

        # 15. Woven Burgundy-and-Gold Diplomatic Carpet Runner (512px)
        cx_c = np.abs(xx - 0.5)
        cy_c = np.abs(yy - 0.5)
        edge_d = np.maximum(cx_c, cy_c)
        # Concentric Senatorial gold double border + geometric key corners + center diamond medallion
        b_outer = ((edge_d > 0.415) & (edge_d < 0.455)).astype(np.float32)
        b_inner = ((edge_d > 0.365) & (edge_d < 0.388)).astype(np.float32)
        # Geometric key pattern between borders
        key_band = (
            (edge_d >= 0.388)
            & (edge_d <= 0.415)
            & ((((xx * 24.0).astype(np.int32) + (yy * 24.0).astype(np.int32)) % 2) == 0)
        ).astype(np.float32) * 0.70
        med_d = cx_c * 1.15 + cy_c * 1.45
        med_ring = ((med_d > 0.22) & (med_d < 0.255)).astype(np.float32)
        med_core = (med_d < 0.14).astype(np.float32) * 0.55
        gold_c = np.clip(b_outer + b_inner + key_band + med_ring + med_core, 0.0, 1.0)
        # Woven pile warp/weft texture + walked-in subtle dust patina
        pile = 0.5 * (np.sin(xx * S * 0.9) * np.sin(yy * S * 0.9)) + 0.5
        dust_c = np.clip((n_med - 0.52) * 2.0, 0.0, 1.0) * 0.15
        car_r = (0.31 + 0.06 * n_fine + 0.04 * pile) * (1.0 - gold_c) + (0.64 + 0.08 * pile) * gold_c + 0.10 * dust_c
        car_g = (0.075 + 0.02 * n_fine + 0.02 * pile) * (1.0 - gold_c) + (0.49 + 0.06 * pile) * gold_c + 0.09 * dust_c
        car_b = (0.095 + 0.02 * n_fine + 0.02 * pile) * (1.0 - gold_c) + (0.21 + 0.04 * pile) * gold_c + 0.08 * dust_c
        car_h = np.clip(0.45 + 0.18 * pile + 0.16 * gold_c + 0.10 * n_fine, 0.0, 1.0)
        car_orm = np.stack([
            np.clip(0.84 + 0.14 * pile - 0.08 * dust_c, 0.55, 1.0),
            np.clip(0.88 - 0.20 * gold_c + 0.06 * dust_c, 0.58, 0.96),
            np.clip(0.0 + 0.24 * gold_c, 0.0, 0.30),
        ], axis=-1)
        specs["vip_carpet"] = dict(
            albedo=np.clip(np.stack([car_r, car_g, car_b], axis=-1), 0.0, 1.0),
            normal=height_to_normal(car_h, 2.2),
            orm=car_orm,
        )

        return specs

    # --- Lazy Per-Scene Material Cache (packs ONLY materials actually used by each GLB) ---
    class LazyMats:
        def __init__(self, tmp_dir: Path, specs: dict[str, dict[str, Any]]):
            self.tmp_dir = tmp_dir
            self.specs = specs
            self._bound: dict[str, Any] = {}

        def reset(self) -> None:
            self._bound.clear()

        def __getitem__(self, key: str) -> Any:
            if key not in self._bound:
                self._bound[key] = make_pbr_mat(f"pr_har152_{key}", self.tmp_dir, **self.specs[key])
            return self._bound[key]

    # --- Watertight Thickened Rumpled Blanket Builder (0 Red-Checker Backfaces, 0% Inv UVs) ---
    def add_watertight_rumpled_blanket(
        bm: bmesh.types.BMesh,
        x0: float,
        x1: float,
        y0: float,
        y1: float,
        mattress_top_z: float,
        drape_drop: float = 0.28,
        thickness: float = 0.024,
        nx: int = 20,
        ny: int = 18,
    ) -> None:
        """
        Builds a 100% closed watertight 2-manifold thickened blanket draped over the bed with:
          - Strictly monotonic (u, v) XY parameterization (det(J) > 0 everywhere -> ZERO self-crossing
            and ZERO inverted backfaces from any angle including straight overhead!) where the top-left
            corner edge tapers back smoothly to expose the quilted ivory sheet.
          - A separate closed watertight thickened turned-back diagonal flap resting cleanly atop the
            crease so the Exile's disturbed awakening silhouette reads crisply with 0 backfaces!
          - Natural draped skirts overhanging the foot (-Y) and sides of the mattress.
        """
        w = x1 - x0
        l = y1 - y0

        def _build_closed_cloth_patch(
            grid_top: list[list[Vector]],
            grid_bot: list[list[Vector]],
        ) -> None:
            sub = bmesh.new()
            ny_p = len(grid_top) - 1
            nx_p = len(grid_top[0]) - 1
            vt = [[sub.verts.new(p) for p in row] for row in grid_top]
            vb = [[sub.verts.new(p) for p in row] for row in grid_bot]
            uv_l = sub.loops.layers.uv.verify()

            for iy in range(ny_p):
                v0, v1 = iy / ny_p, (iy + 1) / ny_p
                for ix in range(nx_p):
                    u0, u1 = ix / nx_p, (ix + 1) / nx_p
                    ft = sub.faces.new([vt[iy][ix], vt[iy][ix + 1], vt[iy + 1][ix + 1], vt[iy + 1][ix]])
                    for lp, uv in zip(ft.loops, [(u0, v0), (u1, v0), (u1, v1), (u0, v1)]):
                        lp[uv_l].uv = uv
                    fb = sub.faces.new([vb[iy][ix], vb[iy + 1][ix], vb[iy + 1][ix + 1], vb[iy][ix + 1]])
                    for lp, uv in zip(fb.loops, [(u0, v0), (u0, v1), (u1, v1), (u1, v0)]):
                        lp[uv_l].uv = uv

            for ix in range(nx_p):
                u0, u1 = ix / nx_p, (ix + 1) / nx_p
                f0 = sub.faces.new([vb[0][ix], vb[0][ix + 1], vt[0][ix + 1], vt[0][ix]])
                for lp, uv in zip(f0.loops, [(u0, 0.01), (u1, 0.01), (u1, 0.05), (u0, 0.05)]):
                    lp[uv_l].uv = uv
                f1 = sub.faces.new([vt[ny_p][ix], vt[ny_p][ix + 1], vb[ny_p][ix + 1], vb[ny_p][ix]])
                for lp, uv in zip(f1.loops, [(u0, 0.95), (u1, 0.95), (u1, 0.99), (u0, 0.99)]):
                    lp[uv_l].uv = uv
            for iy in range(ny_p):
                v0, v1 = iy / ny_p, (iy + 1) / ny_p
                f2 = sub.faces.new([vt[iy][0], vt[iy + 1][0], vb[iy + 1][0], vb[iy][0]])
                for lp, uv in zip(f2.loops, [(0.01, v0), (0.01, v1), (0.05, v1), (0.05, v0)]):
                    lp[uv_l].uv = uv
                f3 = sub.faces.new([vb[iy][nx_p], vb[iy + 1][nx_p], vt[iy + 1][nx_p], vt[iy][nx_p]])
                for lp, uv in zip(f3.loops, [(0.95, v0), (0.95, v1), (0.99, v1), (0.99, v0)]):
                    lp[uv_l].uv = uv

            bmesh.ops.recalc_face_normals(sub, faces=sub.faces)
            ensure_positive_uvs(sub)
            tmp = bpy.data.meshes.new("_tmp_blanket")
            sub.to_mesh(tmp)
            sub.free()
            bm.from_mesh(tmp)
            bpy.data.meshes.remove(tmp)

        # 1. Main draped blanket body (strictly monotonic px(u), py(u, v) -> ZERO fold-over inversions!)
        pts_top: list[list[Vector]] = []
        pts_bot: list[list[Vector]] = []
        for iy in range(ny + 1):
            v = iy / ny  # 0 = foot (-Y), 1 = disturbed top edge (+Y)
            row_t: list[Vector] = []
            row_b: list[Vector] = []
            for ix in range(nx + 1):
                u = ix / nx  # 0 = left (-X), 1 = right (+X)

                # Smoothly recessed left-top diagonal edge: y_max(u) dips from y1 down by 0.44m on left side,
                # while v scales strictly monotonically from y0 to y_max(u) so dpy/dv > 0 EVERYWHERE!
                cut_left = max(0.0, 1.0 - u / 0.56)
                y_max_u = y1 - 0.46 * (cut_left * cut_left)

                # Strictly monotonic X with smooth side drape overhang
                if u < 0.08:
                    t_l = (0.08 - u) / 0.08
                    px = x0 + 0.08 * w - 0.055 * (t_l ** 0.85)
                    drop_x = drape_drop * 0.72 * (t_l ** 1.45)
                elif u > 0.90:
                    t_r = (u - 0.90) / 0.10
                    px = x0 + 0.90 * w + 0.060 * (t_r ** 0.85)
                    drop_x = drape_drop * 0.92 * (t_r ** 1.45)
                else:
                    px = x0 + u * w
                    drop_x = 0.0

                # Strictly monotonic Y with smooth foot drape overhang
                if v < 0.12:
                    t_f = (0.12 - v) / 0.12
                    py = y0 + 0.12 * (y_max_u - y0) - 0.060 * (t_f ** 0.85)
                    drop_y = drape_drop * (t_f ** 1.45)
                else:
                    py = y0 + v * (y_max_u - y0)
                    drop_y = 0.0

                drop = max(drop_x, drop_y)
                flat_w = 1.0 - min(1.0, drop / max(drape_drop, 0.01))
                # Soft organic rumpled ripples + gentle ridge along the recessed top edge
                crease_ridge = 0.026 * (v ** 3) * cut_left * flat_w
                ripple = (
                    0.012 * (math.sin(u * 10.5 + v * 5.0) * 0.5 + 0.5)
                    + 0.008 * (math.cos(v * 8.5 - u * 4.2) * 0.5 + 0.5)
                    + 0.005 * (math.sin((u + v) * 16.0) * 0.5 + 0.5)
                ) * flat_w

                pz = mattress_top_z + 0.022 - drop + crease_ridge + ripple
                row_t.append(Vector((px, py, pz)))
                inward_x = -0.018 if u > 0.90 else (0.018 if u < 0.08 else 0.0)
                inward_y = 0.018 if v < 0.12 else 0.0
                dz_b = -thickness if drop < 0.08 else -thickness * 0.55
                row_b.append(Vector((px + inward_x, py + inward_y, pz + dz_b)))
            pts_top.append(row_t)
            pts_bot.append(row_b)

        _build_closed_cloth_patch(pts_top, pts_bot)

        # 2. Separate closed watertight turned-back folded blanket flap resting cleanly atop the left-top crease!
        #    Strictly monotonic (uf, vf) in local rotated crease frame -> GUARANTEED 0 inverted backfaces!
        fnx, fny = 10, 8
        flap_t: list[list[Vector]] = []
        flap_b: list[list[Vector]] = []
        for iy in range(fny + 1):
            vf = iy / fny
            rt: list[Vector] = []
            rb: list[Vector] = []
            for ix in range(fnx + 1):
                uf = ix / fnx
                # Crease line runs diagonally from (x0 + 0.09*w, y1 - 0.44) to (x0 + 0.56*w, y1 - 0.01)
                cx_line = (x0 + 0.09 * w) + uf * (0.47 * w)
                cy_line = (y1 - 0.44) + uf * 0.43
                # Flap folds forward-right (-Y, +X) cleanly away from the diagonal crease
                # Taper flap width gently at both ends (strictly > 0.03m so zero degenerate triangles!)
                span = 0.06 + 0.30 * math.sin(uf * math.pi)
                fx = cx_line + vf * span * 0.46
                fy = cy_line - vf * span * 0.88
                # Natural pillowed cloth arch peaking right behind the folded lip
                arch = 0.032 * math.sin(vf * math.pi) * (0.65 + 0.35 * math.sin(uf * math.pi))
                wave = 0.008 * (math.sin(uf * 9.0 + vf * 6.0) * 0.5 + 0.5)
                fz = mattress_top_z + 0.048 + arch + wave
                rt.append(Vector((fx, fy, fz)))
                rb.append(Vector((fx, fy, fz - 0.018)))
            flap_t.append(rt)
            flap_b.append(rb)

        _build_closed_cloth_patch(flap_t, flap_b)

    # --- Helper: Recessed Warm Brass Sconce Fixture (facing -Y) ---
    def add_recessed_brass_sconce(
        bm_brass: bmesh.types.BMesh,
        bm_bronze: bmesh.types.BMesh,
        bm_amber: bmesh.types.BMesh,
        cx: float,
        cy: float,
        cz: float,
        scale: float = 1.0,
    ) -> None:
        s = scale
        # Ornate octagonal backplate flush against pilaster
        add_beveled_box(bm_bronze, (cx, cy - 0.012 * s, cz), (0.14 * s, 0.024 * s, 0.30 * s), bevel=0.006 * s)
        add_beveled_box(bm_brass, (cx, cy - 0.024 * s, cz), (0.11 * s, 0.018 * s, 0.25 * s), bevel=0.005 * s)
        # Upper & lower brass crown caps framing the warm amber lens
        add_tapered_box(
            bm_brass,
            (cx, cy - 0.056 * s, cz + 0.115 * s),
            (0.13 * s, 0.08 * s),
            (0.09 * s, 0.05 * s),
            0.038 * s,
            bevel=0.005 * s,
        )
        add_tapered_box(
            bm_brass,
            (cx, cy - 0.054 * s, cz - 0.115 * s),
            (0.08 * s, 0.045 * s),
            (0.13 * s, 0.075 * s),
            0.038 * s,
            bevel=0.005 * s,
        )
        # Recessed frosted warm amber glass diffuser cylinder (<= 0.68 sRGB)
        add_cylinder(bm_amber, (cx, cy - 0.050 * s, cz), 0.038 * s, 0.038 * s, 0.19 * s, segs=12)
        # 3 sculpted vertical brass louver ribs shielding the diffuser (no raw glowing slab!)
        for ang_deg in (-52.0, 0.0, 52.0):
            rad = math.radians(ang_deg)
            rx = cx + math.sin(rad) * 0.046 * s
            ry = cy - 0.050 * s - math.cos(rad) * 0.046 * s
            add_beveled_box(bm_brass, (rx, ry, cz), (0.010 * s, 0.016 * s, 0.205 * s), bevel=0.002 * s)
        # Central horizontal brass collar band
        add_torus_ring(bm_brass, (cx, cy - 0.050 * s, cz), 0.044 * s, 0.006 * s, major_segs=16, minor_segs=6)

    # =========================================================================
    # HERO GLB 1: pr_har152_vip_paneling.glb
    # Senate-grade Corellian mahogany & burgundy-gold jacquard wall paneling
    # with brushed-brass trim & twin recessed warm sconces (2.00m x 0.14m x 2.24m)
    # =========================================================================
    def build_vip_paneling(mats: LazyMats) -> list[Any]:
        bm_wood = bmesh.new()
        bm_jacq = bmesh.new()
        bm_brass = bmesh.new()
        bm_bronze = bmesh.new()
        bm_steel = bmesh.new()
        bm_amber = bmesh.new()

        # Solid backing carcass (X=[-1.00..+1.00], Y=[+0.02..+0.07], Z=[0.00..2.22])
        add_beveled_box(bm_wood, (0.0, 0.045, 1.11), (2.00, 0.050, 2.22), bevel=0.006)
        # Subtle warship steel anchor clips at top/bottom corners (visual contrast!)
        for sx in (-0.94, 0.94):
            for sz in (0.12, 2.12):
                add_beveled_box(bm_steel, (sx, 0.028, sz), (0.08, 0.036, 0.09), bevel=0.004)

        # Heavy stepped mahogany baseboard plinth & dado chair rail
        add_beveled_box(bm_wood, (0.0, 0.002, 0.09), (2.00, 0.090, 0.18), bevel=0.008)
        add_beveled_box(bm_brass, (0.0, -0.042, 0.175), (1.98, 0.016, 0.022), bevel=0.003)
        add_beveled_box(bm_wood, (0.0, 0.005, 0.54), (2.00, 0.082, 0.075), bevel=0.008)
        add_beveled_box(bm_brass, (0.0, -0.036, 0.54), (1.98, 0.014, 0.024), bevel=0.003)

        # Ornate stepped cornice crown along top (Z=2.02..2.24)
        add_beveled_box(bm_wood, (0.0, 0.008, 2.06), (2.00, 0.086, 0.085), bevel=0.008)
        add_beveled_box(bm_brass, (0.0, -0.036, 2.06), (1.98, 0.016, 0.022), bevel=0.003)
        add_beveled_box(bm_wood, (0.0, -0.008, 2.17), (2.00, 0.118, 0.135), bevel=0.010)
        add_beveled_box(bm_brass, (0.0, -0.064, 2.19), (1.99, 0.014, 0.018), bevel=0.003)

        # 4 vertical fluted mahogany pilasters dividing the panel into 3 grand bays
        for px in (-0.93, -0.34, 0.34, 0.93):
            add_beveled_box(bm_wood, (px, 0.004, 1.11), (0.125, 0.076, 1.98), bevel=0.007)
            # Fluted brass center inlay strip + bronze base/capital collars
            add_beveled_box(bm_brass, (px, -0.035, 1.29), (0.022, 0.012, 1.38), bevel=0.002)
            add_beveled_box(bm_bronze, (px, -0.004, 0.22), (0.145, 0.090, 0.075), bevel=0.006)
            add_beveled_box(bm_brass, (px, -0.006, 1.98), (0.148, 0.094, 0.072), bevel=0.006)

        # 3 bays: lower coffered mahogany wainscot + upper tall burgundy-gold jacquard insets
        for bx, bw in ((-0.635, 0.44), (0.0, 0.52), (0.635, 0.44)):
            # Lower coffered dark mahogany panel + brass molding frame
            add_beveled_box(bm_wood, (bx, 0.010, 0.355), (bw, 0.036, 0.26), bevel=0.006)
            add_beveled_box(bm_brass, (bx, -0.006, 0.475), (bw - 0.02, 0.014, 0.014), bevel=0.002)
            add_beveled_box(bm_brass, (bx, -0.006, 0.235), (bw - 0.02, 0.014, 0.014), bevel=0.002)
            # Upper plush Senatorial burgundy-gold jacquard fabric inset
            add_beveled_box(bm_jacq, (bx, 0.014, 1.30), (bw + 0.02, 0.032, 1.36), bevel=0.006)
            # Fine stepped brass picture-frame rails framing the jacquard inset
            for sz in (0.635, 1.965):
                add_beveled_box(bm_brass, (bx, -0.004, sz), (bw + 0.01, 0.016, 0.020), bevel=0.003)
            for sx in (bx - bw * 0.5, bx + bw * 0.5):
                add_beveled_box(bm_brass, (sx, -0.004, 1.30), (0.018, 0.016, 1.34), bevel=0.003)

        # Subtle ornamental Senatorial brass medallion crest centered in middle bay
        add_torus_ring(bm_brass, (0.0, -0.004, 1.66), 0.088, 0.011, major_segs=20, minor_segs=6, rot_xyz=(math.pi * 0.5, 0.0, 0.0))
        add_cylinder(bm_bronze, (0.0, 0.002, 1.66), 0.072, 0.072, 0.018, segs=12, rot_xyz=(math.pi * 0.5, 0.0, 0.0))

        # Twin warm dim recessed brass sconces mounted on inner pilasters (X = +/- 0.34, Z = 1.54)
        for sx in (-0.34, 0.34):
            add_recessed_brass_sconce(bm_brass, bm_bronze, bm_amber, sx, -0.034, 1.54, scale=0.88)

        objs = [
            make_mesh_obj("Panel_Mahogany", bm_wood, mats["mahogany"], smooth=False),
            make_mesh_obj("Panel_Jacquard", bm_jacq, mats["jacquard_wall"], smooth=False),
            make_mesh_obj("Panel_BrassTrim", bm_brass, mats["senate_brass"], smooth=True),
            make_mesh_obj("Panel_BronzeAccents", bm_bronze, mats["bronze_dark"], smooth=False),
            make_mesh_obj("Panel_NavalClips", bm_steel, mats["naval_steel"], smooth=False),
            make_mesh_obj("Panel_WarmSconces", bm_amber, mats["sconce_amber"], smooth=True),
        ]
        return [o for o in objs if o is not None]

    # =========================================================================
    # HERO GLB 2: pr_har152_vip_bed.glb
    # Plush brass-inlaid mahogany diplomat bed, quilted ivory mattress & pillows,
    # watertight disturbed rumpled burgundy blanket, brass side nightstand ledge
    # with dropped HK-50 sedation hypospray & vial, and dim personal reading sconce!
    # =========================================================================
    def build_vip_bed(mats: LazyMats) -> list[Any]:
        bm_wood = bmesh.new()
        bm_brass = bmesh.new()
        bm_bronze = bmesh.new()
        bm_velvet = bmesh.new()
        bm_ivory = bmesh.new()
        bm_blanket = bmesh.new()
        bm_steel = bmesh.new()
        bm_vial = bmesh.new()
        bm_amber = bmesh.new()

        # Shift mattress bed-center slightly left (cx=-0.19) so integrated brass side ledge fits cleanly in X=[-0.99..+0.99]
        bx = -0.19
        bw = 1.52  # mattress width [-0.95..+0.57]
        bl = 2.02  # bed length [-1.01..+1.01]

        # 1. Heavy Corellian Mahogany Bedframe Plinth, Rails & Four Carved Posts
        add_beveled_box(bm_bronze, (bx, 0.0, 0.08), (bw - 0.14, bl - 0.14, 0.16), bevel=0.010)
        # Side & foot mahogany skirt rails with recessed brushed-brass inlay strips
        add_beveled_box(bm_wood, (bx, -bl * 0.5 + 0.04, 0.25), (bw + 0.06, 0.085, 0.24), bevel=0.010)
        add_beveled_box(bm_brass, (bx, -bl * 0.5 - 0.004, 0.25), (bw - 0.04, 0.014, 0.042), bevel=0.003)
        for sgn in (-1.0, 1.0):
            rx = bx + sgn * (bw * 0.5 + 0.025)
            add_beveled_box(bm_wood, (rx, 0.0, 0.25), (0.075, bl, 0.24), bevel=0.010)
            add_beveled_box(bm_brass, (rx + sgn * 0.038, 0.0, 0.25), (0.014, bl - 0.16, 0.042), bevel=0.003)

        # 4 sculpted corner posts (foot posts Z=0..0.72, tall headboard posts Z=0..1.38)
        for px in (bx - bw * 0.5 - 0.02, bx + bw * 0.5 + 0.02):
            # Foot posts
            add_octa_prism(bm_wood, (px, -bl * 0.5 + 0.02, 0.34), (0.11, 0.11), 0.68, chamfer=0.25, bevel=0.008)
            add_cylinder(bm_brass, (px, -bl * 0.5 + 0.02, 0.05), 0.062, 0.056, 0.10, segs=12)
            add_lathe(
                bm_brass,
                [(0.056, 0.66), (0.064, 0.69), (0.036, 0.72), (0.044, 0.76), (0.012, 0.80)],
                segs=14,
                center=(px, -bl * 0.5 + 0.02, 0.0),
            )
            # Tall headboard posts
            add_octa_prism(bm_wood, (px, bl * 0.5 - 0.02, 0.66), (0.12, 0.12), 1.32, chamfer=0.25, bevel=0.008)
            add_cylinder(bm_brass, (px, bl * 0.5 - 0.02, 0.05), 0.066, 0.060, 0.10, segs=12)
            add_lathe(
                bm_brass,
                [(0.060, 1.28), (0.070, 1.31), (0.040, 1.34), (0.048, 1.37), (0.010, 1.40)],
                segs=14,
                center=(px, bl * 0.5 - 0.02, 0.0),
            )

        # Grand Senatorial Headboard (extending across bed + integrated side sconce wing to X=+0.98!)
        add_beveled_box(bm_wood, (0.0, bl * 0.5 - 0.02, 0.64), (1.96, 0.11, 1.26), bevel=0.014)
        # Crowned top headboard arch molding & brass rail
        add_tapered_box(
            bm_wood,
            (bx, bl * 0.5 - 0.02, 1.31),
            (bw + 0.06, 0.13),
            (bw - 0.18, 0.11),
            0.12,
            bevel=0.010,
        )
        add_beveled_box(bm_brass, (0.0, bl * 0.5 - 0.078, 1.23), (1.90, 0.018, 0.028), bevel=0.004)
        # Plush tufted burgundy velvet headboard backrest cushion framed in brushed brass
        add_cushion_box(bm_velvet, (bx, bl * 0.5 - 0.095, 0.86), (bw - 0.12, 0.09, 0.62), bevel=0.032)
        for sx in (bx - bw * 0.5 + 0.06, bx + bw * 0.5 - 0.06):
            add_beveled_box(bm_brass, (sx, bl * 0.5 - 0.080, 0.86), (0.022, 0.026, 0.64), bevel=0.004)

        # 2. Plush Quilted Ivory-Cream Mattress (Z=0.32..0.56)
        add_cushion_box(bm_ivory, (bx, -0.02, 0.44), (bw - 0.04, bl - 0.14, 0.24), bevel=0.048, segs=3)
        # Piped burgundy-velvet mattress trim band around mid-seam
        add_beveled_box(bm_velvet, (bx, -0.02, 0.34), (bw - 0.01, bl - 0.11, 0.045), bevel=0.008)

        # 3. Sculpted Plump Pillows (slightly disturbed / askew from groggy awakening!)
        add_cushion_box(
            bm_ivory,
            (bx - 0.36, 0.66, 0.61),
            (0.60, 0.38, 0.15),
            bevel=0.052,
            rot_xyz=(0.24, 0.06, -0.08),
        )
        add_cushion_box(
            bm_ivory,
            (bx + 0.33, 0.62, 0.60),
            (0.58, 0.38, 0.14),
            bevel=0.050,
            rot_xyz=(0.18, -0.08, 0.16),
        )
        # Slumped burgundy velvet bolster pillow kicked slightly diagonally
        add_cylinder(
            bm_velvet,
            (bx - 0.26, 0.38, 0.61),
            0.078,
            0.078,
            0.52,
            segs=14,
            rot_xyz=(0.0, math.pi * 0.5, 0.28),
        )

        # 4. Solidified Watertight Disturbed Rumpled Burgundy Blanket (0 red-checker backfaces!)
        add_watertight_rumpled_blanket(
            bm_blanket,
            x0=bx - bw * 0.5 - 0.02,
            x1=bx + bw * 0.5 + 0.02,
            y0=-bl * 0.5 + 0.02,
            y1=0.28,
            mattress_top_z=0.568,
            drape_drop=0.28,
            thickness=0.022,
            nx=20,
            ny=18,
        )

        # 5. Integrated Mahogany & Brass Nightstand Ledge (X=+0.60..+0.98, Y=+0.44..+0.96, Z=0.00..0.56)
        nx_c, ny_c = 0.79, 0.69
        add_beveled_box(bm_wood, (nx_c, ny_c, 0.27), (0.38, 0.48, 0.54), bevel=0.010)
        # Brass-trimmed nightstand drawer front + pulls
        for dz_dr in (0.17, 0.37):
            add_beveled_box(bm_wood, (nx_c, ny_c - 0.245, dz_dr), (0.31, 0.022, 0.14), bevel=0.005)
            add_beveled_box(bm_brass, (nx_c, ny_c - 0.262, dz_dr), (0.11, 0.018, 0.016), bevel=0.003)
        # Recessed brushed-brass top ledge tray (Z=0.555)
        add_beveled_box(bm_brass, (nx_c, ny_c, 0.555), (0.39, 0.49, 0.024), bevel=0.005)
        add_beveled_box(bm_bronze, (nx_c, ny_c, 0.568), (0.34, 0.44, 0.008), bevel=0.002)

        # 6. HK-50 Sedation Aftermath Props on Brass Nightstand Ledge (Z >= 0.572, hero-readable scale!)
        # 6a. Dropped Sedation Hypospray Injector (lying casually angled on its side)
        hypo_rot = (math.pi * 0.5, 0.0, 0.56)
        # Main machined naval-steel injector barrel
        add_cylinder(bm_steel, (0.75, 0.62, 0.600), 0.026, 0.023, 0.175, segs=12, rot_xyz=hypo_rot)
        # Brass pressure collar & needle nozzle shroud
        add_cylinder(bm_brass, (0.69, 0.52, 0.600), 0.030, 0.016, 0.044, segs=12, rot_xyz=hypo_rot)
        add_cylinder(bm_steel, (0.66, 0.48, 0.600), 0.008, 0.005, 0.042, segs=10, rot_xyz=hypo_rot)
        # Glowing dim pale-teal sedation ampoule cartridge clipped into side of hypospray
        add_cylinder(bm_vial, (0.78, 0.66, 0.624), 0.016, 0.016, 0.092, segs=10, rot_xyz=hypo_rot)
        # Angled trigger handle resting flat on tray
        add_beveled_box(bm_bronze, (0.81, 0.68, 0.592), (0.034, 0.086, 0.028), bevel=0.005, rot_xyz=(0.0, 0.0, -0.95))

        # 6b. Rolled Empty Medical Sedation Vial + Popped Brass Cap
        vial_rot = (math.pi * 0.5, 0.0, -0.45)
        add_cylinder(bm_vial, (0.88, 0.79, 0.592), 0.019, 0.019, 0.086, segs=12, rot_xyz=vial_rot)
        add_cylinder(bm_brass, (0.85, 0.83, 0.592), 0.020, 0.020, 0.015, segs=12, rot_xyz=vial_rot)
        # Detached cap lying nearby
        add_cylinder(bm_brass, (0.92, 0.69, 0.585), 0.018, 0.017, 0.022, segs=12)

        # 7. Dim Personal Brass Reading Sconce mounted on headboard wing above nightstand (X=+0.79, Z=1.02)
        add_recessed_brass_sconce(bm_brass, bm_bronze, bm_amber, nx_c, bl * 0.5 - 0.078, 1.02, scale=0.72)

        objs = [
            make_mesh_obj("Bed_MahoganyFrame", bm_wood, mats["mahogany"], smooth=False),
            make_mesh_obj("Bed_BrassTrim", bm_brass, mats["senate_brass"], smooth=True),
            make_mesh_obj("Bed_BronzeBase", bm_bronze, mats["bronze_dark"], smooth=False),
            make_mesh_obj("Bed_BurgundyVelvet", bm_velvet, mats["burgundy_velvet"], smooth=True),
            make_mesh_obj("Bed_IvoryMattress", bm_ivory, mats["ivory_linen"], smooth=True),
            make_mesh_obj("Bed_RumpledBlanket", bm_blanket, mats["burgundy_blanket"], smooth=True),
            make_mesh_obj("Bed_HypospraySteel", bm_steel, mats["naval_steel"], smooth=True),
            make_mesh_obj("Bed_SedationVials", bm_vial, mats["sedation_vial"], smooth=True),
            make_mesh_obj("Bed_ReadingSconce", bm_amber, mats["sconce_amber"], smooth=True),
        ]
        return [o for o in objs if o is not None]

    # =========================================================================
    # HERO GLB 3: pr_har152_vip_lounge.glb
    # Tufted burgundy-leather Republic diplomat settee, carved bronze-and-darkwood
    # low table, overturned crystal/brass wine carafe, spilled dark wine ring,
    # tipped goblet, and scattered Canon Aurebesh Senate briefing datapads!
    # =========================================================================
    def build_vip_lounge(mats: LazyMats) -> list[Any]:
        bm_wood = bmesh.new()
        bm_velvet = bmesh.new()
        bm_ivory = bmesh.new()
        bm_brass = bmesh.new()
        bm_bronze = bmesh.new()
        bm_steel = bmesh.new()
        bm_crystal = bmesh.new()
        bm_wine = bmesh.new()
        bm_pad = bmesh.new()

        # --- PART A: Tufted Burgundy-Leather Diplomat Settee (Y = +0.20..+0.92, facing -Y) ---
        sy = 0.56
        # Carved mahogany plinth & swept back shell
        add_beveled_box(bm_wood, (0.0, sy, 0.21), (2.00, 0.72, 0.14), bevel=0.012)
        add_beveled_box(bm_brass, (0.0, sy - 0.362, 0.21), (1.94, 0.014, 0.028), bevel=0.003)
        # 4 tapered bronze-capped legs (grounded flush at Z=0.000)
        for lx in (-0.90, 0.90):
            for ly in (sy - 0.28, sy + 0.28):
                add_cylinder(bm_wood, (lx, ly, 0.10), 0.030, 0.044, 0.16, segs=10)
                add_cylinder(bm_brass, (lx, ly, 0.028), 0.034, 0.032, 0.056, segs=10)

        # Curved mahogany outer backrest frame + brass crown bar
        add_tapered_box(
            bm_wood,
            (0.0, sy + 0.31, 0.58),
            (2.02, 0.12),
            (1.94, 0.10),
            0.66,
            bevel=0.014,
            rot_xyz=(-0.10, 0.0, 0.0),
        )
        add_beveled_box(bm_brass, (0.0, sy + 0.28, 0.91), (1.92, 0.055, 0.032), bevel=0.006)

        # Twin swept sleigh armrests (mahogany outer shell + plush burgundy leather arm pads + brass inlay)
        for sgn in (-1.0, 1.0):
            ax = sgn * 0.94
            add_tapered_box(
                bm_wood,
                (ax, sy - 0.02, 0.44),
                (0.16, 0.74),
                (0.18, 0.70),
                0.40,
                bevel=0.016,
            )
            add_cushion_box(bm_velvet, (ax, sy - 0.02, 0.65), (0.19, 0.70, 0.11), bevel=0.036)
            # Brass decorative scroll strip along arm front face
            add_beveled_box(bm_brass, (ax, sy - 0.382, 0.44), (0.042, 0.016, 0.36), bevel=0.004)
            for tz in (0.31, 0.44, 0.57):
                add_cylinder(bm_brass, (ax, sy - 0.392, tz), 0.014, 0.014, 0.012, segs=10, rot_xyz=(math.pi * 0.5, 0.0, 0.0))

        # 3 plump tufted burgundy-leather seat cushions + 3 angled backrest cushions
        for cx in (-0.56, 0.0, 0.56):
            add_cushion_box(bm_velvet, (cx, sy - 0.04, 0.36), (0.55, 0.60, 0.18), bevel=0.044, segs=3)
            add_cushion_box(
                bm_velvet,
                (cx, sy + 0.19, 0.65),
                (0.55, 0.17, 0.46),
                bevel=0.042,
                segs=3,
                rot_xyz=(-0.16, 0.0, 0.0),
            )
        # Casually slumped ivory-silk throw pillow in the left corner of the settee
        add_cushion_box(
            bm_ivory,
            (-0.68, sy + 0.02, 0.54),
            (0.32, 0.14, 0.30),
            bevel=0.042,
            rot_xyz=(-0.28, 0.22, 0.38),
        )

        # --- PART B: Carved Bronze & Darkwood Low Cocktail Table (Y = -0.88..-0.20, Z = 0..0.42) ---
        ty = -0.54
        # Chamfered octagonal mahogany tabletop (1.28m x 0.68m, Z = 0.36..0.42)
        add_octa_prism(bm_wood, (0.0, ty, 0.39), (1.28, 0.68), 0.062, chamfer=0.18, bevel=0.008)
        # Recessed brushed-brass inlay framing the tabletop perimeter
        add_octa_prism(bm_brass, (0.0, ty, 0.418), (1.16, 0.56), 0.010, chamfer=0.18, bevel=0.003)
        add_octa_prism(bm_wood, (0.0, ty, 0.421), (1.10, 0.50), 0.008, chamfer=0.18, bevel=0.002)
        # Lower mahogany & brass shelf (Z=0.14)
        add_beveled_box(bm_wood, (0.0, ty, 0.14), (1.02, 0.44, 0.032), bevel=0.006)
        # Sculpted cast-bronze arched trestle legs + brass foot pads (grounded flush at Z=0.000)
        for sgn in (-1.0, 1.0):
            lx = sgn * 0.49
            add_beveled_box(bm_bronze, (lx, ty, 0.035), (0.075, 0.52, 0.070), bevel=0.008)
            add_beveled_box(bm_brass, (lx, ty, 0.012), (0.088, 0.54, 0.024), bevel=0.004)
            for ly in (ty - 0.19, ty + 0.19):
                add_cylinder(bm_bronze, (lx, ly, 0.20), 0.030, 0.038, 0.32, segs=10)
                add_torus_ring(bm_brass, (lx, ly, 0.20), 0.038, 0.008, major_segs=14, minor_segs=6)
            add_beveled_box(bm_bronze, (lx, ty, 0.34), (0.065, 0.48, 0.042), bevel=0.006)

        # --- PART C: Wasteland-of-Luxury Narrative Clutter on Tabletop (Z = 0.425) ---
        top_z = 0.425
        # 1. Spilled Dark-Garnet Corellian Wine Stain (organic overlapping thin glossy puddles, Z=+0.004m above top)
        add_cylinder(bm_wine, (-0.01, ty + 0.04, top_z + 0.0025), 0.165, 0.162, 0.005, segs=20)
        add_cylinder(bm_wine, (0.12, ty - 0.04, top_z + 0.0025), 0.115, 0.112, 0.005, segs=18)
        add_cylinder(bm_wine, (-0.11, ty - 0.03, top_z + 0.0025), 0.085, 0.082, 0.005, segs=16)

        # 2. Overturned Faceted Crystal & Brass Wine Carafe (lying on its side spilling into the wine puddle)
        carafe_prof = [
            (0.052, 0.00),
            (0.066, 0.03),
            (0.072, 0.09),
            (0.058, 0.16),
            (0.026, 0.21),
            (0.022, 0.26),
            (0.032, 0.29),
        ]
        # Resting on side: center Z = top_z + 0.066
        add_lathe(
            bm_crystal,
            carafe_prof,
            segs=14,
            center=(-0.29, ty + 0.10, top_z + 0.066),
            rot_xyz=(math.pi * 0.5, 0.0, -1.18),
        )
        # Ornate brass decanter collar & base ring matching carafe tilt
        add_cylinder(
            bm_brass,
            (-0.11, ty + 0.02, top_z + 0.056),
            0.027,
            0.027,
            0.028,
            segs=14,
            rot_xyz=(math.pi * 0.5, 0.0, -1.18),
        )
        # Detached faceted crystal & brass stopper rolled nearby
        add_cylinder(bm_brass, (-0.36, ty - 0.08, top_z + 0.016), 0.016, 0.014, 0.026, segs=10, rot_xyz=(math.pi * 0.5, 0.0, 0.45))
        add_cylinder(bm_crystal, (-0.39, ty - 0.09, top_z + 0.018), 0.022, 0.018, 0.024, segs=10, rot_xyz=(math.pi * 0.5, 0.0, 0.45))

        # 3. Tipped Brass-Stemmed Wine Goblet (rolled onto its rim beside the spill)
        gob_prof = [
            (0.034, 0.00),
            (0.010, 0.015),
            (0.008, 0.075),
            (0.028, 0.095),
            (0.040, 0.135),
            (0.036, 0.165),
        ]
        add_lathe(
            bm_brass,
            gob_prof[:3],
            segs=12,
            center=(0.14, ty - 0.12, top_z + 0.036),
            rot_xyz=(math.pi * 0.5, 0.0, 2.35),
        )
        add_lathe(
            bm_crystal,
            gob_prof[2:],
            segs=14,
            center=(0.14, ty - 0.12, top_z + 0.036),
            rot_xyz=(math.pi * 0.5, 0.0, 2.35),
        )

        # 4. Upright Half-Empty Wine Goblet on left end of table
        add_lathe(bm_brass, gob_prof[:3], segs=12, center=(-0.46, ty - 0.11, top_z))
        add_lathe(bm_crystal, gob_prof[2:], segs=14, center=(-0.46, ty - 0.11, top_z))
        add_cylinder(bm_wine, (-0.46, ty - 0.11, top_z + 0.120), 0.033, 0.035, 0.012, segs=14)

        # 5. Scattered Canon Aurebesh Senate Briefing Datapads (2 on tabletop + 1 on lower shelf)
        def add_aurebesh_datapad(px: float, py: float, pz: float, yaw: float) -> None:
            r = (0.0, 0.0, yaw)
            add_beveled_box(bm_steel, (px, py, pz + 0.009), (0.19, 0.25, 0.018), bevel=0.004, rot_xyz=r)
            add_beveled_box(bm_brass, (px, py, pz + 0.012), (0.175, 0.235, 0.014), bevel=0.003, rot_xyz=r)
            # Crisp upright Aurebesh screen panel on top face (solid thin beveled slab, 0 backfaces!)
            sub_s = bmesh.new()
            uv_l = sub_s.loops.layers.uv.verify()
            hx_s, hy_s, hz_s = 0.074, 0.098, 0.003
            bmesh.ops.create_cube(sub_s, size=1.0)
            for v in sub_s.verts:
                v.co.x *= 2.0 * hx_s
                v.co.y *= 2.0 * hy_s
                v.co.z *= 2.0 * hz_s
            bmesh.ops.recalc_face_normals(sub_s, faces=sub_s.faces)
            for f in sub_s.faces:
                if abs(f.normal.z) > 0.5:
                    for lp in f.loops:
                        u = (lp.vert.co.x / (2.0 * hx_s)) + 0.5
                        v_c = (lp.vert.co.y / (2.0 * hy_s)) + 0.5
                        lp[uv_l].uv = (u, v_c)
                elif abs(f.normal.x) > 0.5:
                    for lp in f.loops:
                        lp[uv_l].uv = (0.02 + 0.06 * ((lp.vert.co.y / (2.0 * hy_s)) + 0.5), 0.02 + 0.06 * ((lp.vert.co.z / (2.0 * hz_s)) + 0.5))
                else:
                    for lp in f.loops:
                        lp[uv_l].uv = (0.02 + 0.06 * ((lp.vert.co.x / (2.0 * hx_s)) + 0.5), 0.02 + 0.06 * ((lp.vert.co.z / (2.0 * hz_s)) + 0.5))
            m = Matrix.Translation(Vector((px, py, pz + 0.019))) @ Euler(r, "XYZ").to_matrix().to_4x4()
            bmesh.ops.transform(sub_s, matrix=m, verts=sub_s.verts)
            ensure_positive_uvs(sub_s)
            tmp = bpy.data.meshes.new("_tmp_pad")
            sub_s.to_mesh(tmp)
            sub_s.free()
            bm_pad.from_mesh(tmp)
            bpy.data.meshes.remove(tmp)

        add_aurebesh_datapad(0.37, ty + 0.06, top_z, 0.32)
        add_aurebesh_datapad(0.42, ty - 0.07, top_z + 0.019, -0.48)
        add_aurebesh_datapad(-0.26, ty - 0.04, 0.156, 0.72)

        objs = [
            make_mesh_obj("Lounge_Mahogany", bm_wood, mats["mahogany"], smooth=False),
            make_mesh_obj("Lounge_TuftedLeather", bm_velvet, mats["burgundy_velvet"], smooth=True),
            make_mesh_obj("Lounge_ThrowPillow", bm_ivory, mats["ivory_linen"], smooth=True),
            make_mesh_obj("Lounge_BrassTrim", bm_brass, mats["senate_brass"], smooth=True),
            make_mesh_obj("Lounge_BronzeLegs", bm_bronze, mats["bronze_dark"], smooth=False),
            make_mesh_obj("Lounge_DatapadRims", bm_steel, mats["naval_steel"], smooth=False),
            make_mesh_obj("Lounge_CrystalWare", bm_crystal, mats["crystal_carafe"], smooth=True),
            make_mesh_obj("Lounge_SpilledWine", bm_wine, mats["wine_spill"], smooth=True),
            make_mesh_obj("Lounge_AurebeshScreens", bm_pad, mats["aurebesh_datapad"], smooth=False),
        ]
        return [o for o in objs if o is not None]

    # =========================================================================
    # HERO GLB 4: pr_har152_vip_holodesk.glb
    # Ornate Republic diplomatic writing desk with brushed-brass trim,
    # half-unpacked personal luggage case, dimmed Canon Aurebesh Senate
    # holo-plaque (<= 0.70 sRGB, zero English), PLUS flush Z=+0.008m woven
    # burgundy-and-gold diplomatic carpet runner!
    # =========================================================================
    def build_vip_holodesk(mats: LazyMats) -> list[Any]:
        bm_carpet = bmesh.new()
        bm_wood = bmesh.new()
        bm_velvet = bmesh.new()
        bm_ivory = bmesh.new()
        bm_brass = bmesh.new()
        bm_bronze = bmesh.new()
        bm_steel = bmesh.new()
        bm_holo = bmesh.new()
        bm_pad = bmesh.new()

        # --- PART A: Flush Woven Burgundy-and-Gold Diplomatic Carpet Runner (Z = 0.000..0.008 m!) ---
        # Custom planar upright UV [0..1] across top woven face so double border & Senate medallion read crisply!
        sub_c = bmesh.new()
        uv_c = sub_c.loops.layers.uv.verify()
        cw, cd, ch = 2.72, 1.60, 0.008
        bmesh.ops.create_cube(sub_c, size=1.0)
        for v in sub_c.verts:
            v.co.x *= cw
            v.co.y *= cd
            v.co.z = (v.co.z + 0.5) * ch  # Z strictly in [0.000 .. +0.008]
        # Subtle bevel on top perimeter edges so rug lies softly on the steel deck
        top_edges = [e for e in sub_c.edges if all(v.co.z > 0.004 for v in e.verts)]
        bmesh.ops.bevel(sub_c, geom=top_edges, offset=0.004, segments=1, affect="EDGES")
        bmesh.ops.recalc_face_normals(sub_c, faces=sub_c.faces)
        for f in sub_c.faces:
            if abs(f.normal.z) > 0.35:
                for lp in f.loops:
                    lp[uv_c].uv = (lp.vert.co.x / cw + 0.5, lp.vert.co.y / cd + 0.5)
            elif abs(f.normal.x) > abs(f.normal.y):
                for lp in f.loops:
                    lp[uv_c].uv = (lp.vert.co.y / cd + 0.5, 0.02 + 0.04 * (lp.vert.co.z / ch))
            else:
                for lp in f.loops:
                    lp[uv_c].uv = (lp.vert.co.x / cw + 0.5, 0.02 + 0.04 * (lp.vert.co.z / ch))
        ensure_positive_uvs(sub_c)
        tmp_c = bpy.data.meshes.new("_tmp_carpet")
        sub_c.to_mesh(tmp_c)
        sub_c.free()
        bm_carpet.from_mesh(tmp_c)
        bpy.data.meshes.remove(tmp_c)

        # Fine tarnished-brass braided end fringe strips at X = +/- 1.365 (flush Z = 0.000..0.006)
        for sgn in (-1.0, 1.0):
            add_beveled_box(bm_brass, (sgn * 1.368, 0.0, 0.003), (0.022, cd - 0.06, 0.006), bevel=0.001)

        floor_z = 0.008  # Everything rests cleanly ON top of the flush Z=+0.008m carpet!

        # --- PART B: Ornate Republic Diplomatic Writing Desk (center X=-0.12, Y=0.0, width 1.60m x 0.88m) ---
        dx_d = -0.12
        # Twin stepped mahogany drawer pedestals (left X=-0.68, right X=+0.44)
        for px in (dx_d - 0.56, dx_d + 0.56):
            # Recessed dark-bronze kick plinth
            add_beveled_box(bm_bronze, (px, 0.0, floor_z + 0.04), (0.40, 0.74, 0.08), bevel=0.006)
            # Mahogany pedestal cabinet body
            add_beveled_box(bm_wood, (px, 0.0, floor_z + 0.40), (0.44, 0.78, 0.64), bevel=0.010)
            # Corner brushed-brass vertical guard rails
            for sx in (-0.22, 0.22):
                for sy_c in (-0.39, 0.39):
                    add_beveled_box(bm_brass, (px + sx, sy_c, floor_z + 0.40), (0.022, 0.022, 0.63), bevel=0.004)
            # 3 brass-trimmed drawers on front (-Y) side + decorative recessed modesty panels on rear (+Y)
            for idx_d, dz_d in enumerate((0.18, 0.38, 0.58)):
                add_beveled_box(bm_wood, (px, -0.398, floor_z + dz_d), (0.35, 0.022, 0.145), bevel=0.005)
                add_beveled_box(bm_brass, (px, -0.415, floor_z + dz_d), (0.12, 0.018, 0.018), bevel=0.003)
            # Side decorative brass inlay frame
            add_beveled_box(bm_brass, (px + (0.224 if px > dx_d else -0.224), 0.0, floor_z + 0.40), (0.012, 0.60, 0.44), bevel=0.003)
            add_beveled_box(bm_wood, (px + (0.227 if px > dx_d else -0.227), 0.0, floor_z + 0.40), (0.010, 0.54, 0.38), bevel=0.002)

        # Modesty back panel between pedestals (facing guest/visitor side +Y with Senate medallion)
        add_beveled_box(bm_wood, (dx_d, 0.24, floor_z + 0.41), (0.72, 0.055, 0.60), bevel=0.008)
        add_beveled_box(bm_brass, (dx_d, 0.272, floor_z + 0.41), (0.58, 0.014, 0.44), bevel=0.003)
        add_beveled_box(bm_velvet, (dx_d, 0.276, floor_z + 0.41), (0.52, 0.012, 0.38), bevel=0.002, segs=1)
        # Center lap drawer under desktop
        add_beveled_box(bm_wood, (dx_d, -0.10, floor_z + 0.66), (0.70, 0.58, 0.10), bevel=0.008)
        add_beveled_box(bm_brass, (dx_d, -0.396, floor_z + 0.66), (0.14, 0.016, 0.016), bevel=0.003)

        # Grand beveled Corellian mahogany desktop (1.60m x 0.88m, top Z = floor_z + 0.772 = 0.780m)
        desk_top = floor_z + 0.772
        add_beveled_box(bm_wood, (dx_d, 0.0, desk_top - 0.032), (1.60, 0.88, 0.064), bevel=0.012)
        add_beveled_box(bm_brass, (dx_d, 0.0, desk_top - 0.032), (1.615, 0.895, 0.018), bevel=0.003)
        # Recessed burgundy-leather writing blotter inset framed by brass corner brackets
        add_beveled_box(bm_velvet, (dx_d, -0.06, desk_top + 0.004), (0.86, 0.48, 0.008), bevel=0.002, segs=1)
        for sx in (-0.43, 0.43):
            for sy_b in (-0.30, 0.18):
                add_beveled_box(bm_brass, (dx_d + sx, sy_b, desk_top + 0.006), (0.048, 0.048, 0.010), bevel=0.002)

        # Low carved brass & bronze diplomatic gallery rail along back edge of desktop (+Y)
        add_beveled_box(bm_brass, (dx_d, 0.40, desk_top + 0.065), (1.48, 0.022, 0.018), bevel=0.004)
        for rx in (-0.70, -0.35, 0.0, 0.35, 0.70):
            add_cylinder(bm_brass, (dx_d + rx, 0.40, desk_top + 0.034), 0.011, 0.011, 0.068, segs=8)

        # --- PART C: Dimmed Canon Aurebesh Senate Holo-Plaque (<= 0.70 sRGB, ZERO English!) ---
        hx_p, hy_p = dx_d - 0.02, 0.18
        # Octagonal bronze & brass holo-emitter pedestal
        add_octa_prism(bm_bronze, (hx_p, hy_p, desk_top + 0.028), (0.36, 0.18), 0.056, chamfer=0.28, bevel=0.006)
        add_octa_prism(bm_brass, (hx_p, hy_p, desk_top + 0.058), (0.28, 0.13), 0.018, chamfer=0.28, bevel=0.004)
        # Sculpted brass bracket arms cradling the upright holographic Senate plaque
        for sx in (-0.275, 0.275):
            add_beveled_box(bm_brass, (hx_p + sx, hy_p, desk_top + 0.265), (0.022, 0.024, 0.34), bevel=0.004)
            add_cylinder(bm_bronze, (hx_p + sx, hy_p, desk_top + 0.088), 0.016, 0.016, 0.032, segs=10)
        # Solid manifold beveled upright Holo-Plaque slab (0.52m x 0.014m x 0.32m, Z=0.89..1.21m, 0 backfaces!)
        sub_h = bmesh.new()
        uv_h = sub_h.loops.layers.uv.verify()
        pw, pt, ph = 0.52, 0.014, 0.32
        bmesh.ops.create_cube(sub_h, size=1.0)
        for v in sub_h.verts:
            v.co.x *= pw
            v.co.y *= pt
            v.co.z *= ph
        bmesh.ops.recalc_face_normals(sub_h, faces=sub_h.faces)
        for f in sub_h.faces:
            # Map upright [0..1] on BOTH front (-Y) and rear (+Y) faces + clean non-degenerate edge UVs!
            if f.normal.y < -0.5:
                for lp in f.loops:
                    lp[uv_h].uv = (lp.vert.co.x / pw + 0.5, lp.vert.co.z / ph + 0.5)
            elif f.normal.y > 0.5:
                for lp in f.loops:
                    lp[uv_h].uv = (0.5 - lp.vert.co.x / pw, lp.vert.co.z / ph + 0.5)
            elif abs(f.normal.x) > 0.5:
                for lp in f.loops:
                    lp[uv_h].uv = (0.04 + 0.04 * (lp.vert.co.y / pt + 0.5), 0.04 + 0.08 * (lp.vert.co.z / ph + 0.5))
            else:
                for lp in f.loops:
                    lp[uv_h].uv = (0.04 + 0.08 * (lp.vert.co.x / pw + 0.5), 0.04 + 0.04 * (lp.vert.co.y / pt + 0.5))
        m_h = Matrix.Translation(Vector((hx_p, hy_p, desk_top + 0.275)))
        bmesh.ops.transform(sub_h, matrix=m_h, verts=sub_h.verts)
        ensure_positive_uvs(sub_h)
        tmp_h = bpy.data.meshes.new("_tmp_holo")
        sub_h.to_mesh(tmp_h)
        sub_h.free()
        bm_holo.from_mesh(tmp_h)
        bpy.data.meshes.remove(tmp_h)

        # Desktop luxury accessories: brass dispatch tube, leather portfolio folio & Aurebesh stylus-pad
        add_cylinder(bm_brass, (dx_d - 0.56, 0.14, desk_top + 0.022), 0.020, 0.020, 0.22, segs=12, rot_xyz=(math.pi * 0.5, 0.0, 0.35))
        add_beveled_box(bm_velvet, (dx_d + 0.48, -0.06, desk_top + 0.014), (0.28, 0.36, 0.024), bevel=0.004, rot_xyz=(0.0, 0.0, -0.18))
        add_beveled_box(bm_brass, (dx_d + 0.48, -0.06, desk_top + 0.016), (0.04, 0.365, 0.026), bevel=0.003, rot_xyz=(0.0, 0.0, -0.18))
        # Open Senate briefing datapad resting on the blotter
        add_beveled_box(bm_steel, (dx_d - 0.46, -0.16, desk_top + 0.010), (0.18, 0.24, 0.016), bevel=0.003, rot_xyz=(0.0, 0.0, 0.26))
        add_beveled_box(bm_pad, (dx_d - 0.46, -0.16, desk_top + 0.019), (0.14, 0.19, 0.004), bevel=0.001, rot_xyz=(0.0, 0.0, 0.26))

        # --- PART D: Half-Unpacked Personal Diplomatic Luggage Case (X=+1.02, Y=+0.08, angled -14 deg) ---
        lx_c, ly_c = 1.02, 0.08
        l_yaw = math.radians(-14.0)
        lm = Matrix.Translation(Vector((lx_c, ly_c, floor_z))) @ Euler((0.0, 0.0, l_yaw), "XYZ").to_matrix().to_4x4()

        def place_in_luggage(bm_t: bmesh.types.BMesh, fn_add, *args, **kwargs) -> None:
            sub = bmesh.new()
            fn_add(sub, *args, **kwargs)
            bmesh.ops.transform(sub, matrix=lm, verts=sub.verts)
            tmp = bpy.data.meshes.new("_tmp_lug")
            sub.to_mesh(tmp)
            sub.free()
            bm_t.from_mesh(tmp)
            bpy.data.meshes.remove(tmp)

        # Hollow watertight burgundy-leather & mahogany valise bottom shell (0.54m x 0.38m x 0.20m)
        sub_out = bmesh.new()
        sub_in = bmesh.new()
        add_hollow_box(sub_out, sub_in, (0.0, 0.0, 0.105), (0.54, 0.38, 0.21), wall=0.026, floor_thick=0.028, bevel=0.0)
        bmesh.ops.transform(sub_out, matrix=lm, verts=sub_out.verts)
        bmesh.ops.transform(sub_in, matrix=lm, verts=sub_in.verts)
        for s_bm, dst_bm in ((sub_out, bm_velvet), (sub_in, bm_wood)):
            t_m = bpy.data.meshes.new("_tmp_lbox")
            s_bm.to_mesh(t_m)
            s_bm.free()
            dst_bm.from_mesh(t_m)
            bpy.data.meshes.remove(t_m)

        # Brushed-brass corner guards, perimeter frame straps & front clasps on luggage base
        for sx in (-0.265, 0.265):
            for sy_g in (-0.185, 0.185):
                place_in_luggage(bm_brass, add_beveled_box, (sx, sy_g, 0.105), (0.045, 0.045, 0.215), bevel=0.005)
        for sx in (-0.14, 0.14):
            place_in_luggage(bm_wood, add_beveled_box, (sx, 0.0, 0.105), (0.036, 0.392, 0.212), bevel=0.004)
            place_in_luggage(bm_brass, add_beveled_box, (sx, -0.198, 0.175), (0.044, 0.018, 0.052), bevel=0.003)
        # Carry handle on front (-Y) face
        place_in_luggage(bm_bronze, add_beveled_box, (0.0, -0.210, 0.105), (0.14, 0.026, 0.024), bevel=0.004)

        # Hinged-open watertight luggage lid pivoted along rear (+Y = +0.185, Z = 0.21) swung UPWARD 66 deg!
        # Rotating -66 deg around +X swings front edge (-Y) cleanly UPWARD (+Z) into open air!
        lid_piv = Matrix.Translation(Vector((0.0, 0.185, 0.21))) @ Euler((math.radians(-66.0), 0.0, 0.0), "XYZ").to_matrix().to_4x4()
        lid_m = lm @ lid_piv
        sub_lo = bmesh.new()
        sub_li = bmesh.new()
        # Hollow lid inverted (opening downward onto base) so interior lining faces viewer & 100% watertight!
        add_hollow_box(
            sub_lo,
            sub_li,
            (0.0, -0.185, 0.035),
            (0.54, 0.38, 0.070),
            wall=0.024,
            floor_thick=0.022,
            bevel=0.0,
            rot_xyz=(math.pi, 0.0, 0.0),
        )
        bmesh.ops.transform(sub_lo, matrix=lid_m, verts=sub_lo.verts)
        bmesh.ops.transform(sub_li, matrix=lid_m, verts=sub_li.verts)
        for s_bm, dst_bm in ((sub_lo, bm_velvet), (sub_li, bm_ivory)):
            t_m = bpy.data.meshes.new("_tmp_llid")
            s_bm.to_mesh(t_m)
            s_bm.free()
            dst_bm.from_mesh(t_m)
            bpy.data.meshes.remove(t_m)
        # Brass lid corner caps
        sub_lb = bmesh.new()
        for sx in (-0.265, 0.265):
            for sy_g in (-0.370, 0.0):
                add_beveled_box(sub_lb, (sx, sy_g, 0.035), (0.044, 0.044, 0.072), bevel=0.004)
        bmesh.ops.transform(sub_lb, matrix=lid_m, verts=sub_lb.verts)
        t_lb = bpy.data.meshes.new("_tmp_lbr")
        sub_lb.to_mesh(t_lb)
        sub_lb.free()
        bm_brass.from_mesh(t_lb)
        bpy.data.meshes.remove(t_lb)

        # Half-unpacked folded garments & personal silver comm-case spilling cleanly out of open valise!
        place_in_luggage(bm_ivory, add_cushion_box, (-0.08, 0.01, 0.165), (0.31, 0.26, 0.12), bevel=0.034)
        place_in_luggage(bm_velvet, add_cushion_box, (-0.11, -0.10, 0.245), (0.25, 0.23, 0.082), bevel=0.026, rot_xyz=(0.30, 0.08, -0.18))
        place_in_luggage(bm_steel, add_beveled_box, (0.14, -0.02, 0.170), (0.14, 0.20, 0.080), bevel=0.008, rot_xyz=(0.0, 0.14, 0.16))
        place_in_luggage(bm_brass, add_beveled_box, (0.14, -0.02, 0.173), (0.145, 0.030, 0.082), bevel=0.004, rot_xyz=(0.0, 0.14, 0.16))

        objs = [
            make_mesh_obj("Desk_WovenCarpet", bm_carpet, mats["vip_carpet"], smooth=False),
            make_mesh_obj("Desk_Mahogany", bm_wood, mats["mahogany"], smooth=False),
            make_mesh_obj("Desk_LeatherAndLuggage", bm_velvet, mats["burgundy_velvet"], smooth=False),
            make_mesh_obj("Desk_FoldedLinen", bm_ivory, mats["ivory_linen"], smooth=True),
            make_mesh_obj("Desk_BrassTrim", bm_brass, mats["senate_brass"], smooth=True),
            make_mesh_obj("Desk_BronzeBase", bm_bronze, mats["bronze_dark"], smooth=False),
            make_mesh_obj("Desk_NavalCases", bm_steel, mats["naval_steel"], smooth=False),
            make_mesh_obj("Desk_AurebeshHolo", bm_holo, mats["aurebesh_holo"], smooth=False),
            make_mesh_obj("Desk_AurebeshPad", bm_pad, mats["aurebesh_datapad"], smooth=False),
        ]
        return [o for o in objs if o is not None]

    builders = [
        ("pr_har152_vip_paneling", build_vip_paneling, 0.0),
        ("pr_har152_vip_bed", build_vip_bed, 0.0),
        ("pr_har152_vip_lounge", build_vip_lounge, 0.0),
        ("pr_har152_vip_holodesk", build_vip_holodesk, 0.0),
    ]

    models_dir = pack_dir / "models"
    models_dir.mkdir(parents=True, exist_ok=True)
    with tempfile.TemporaryDirectory(prefix="pr_har152_vip_") as td:
        tmp_dir = Path(td)
        specs = make_material_specs()
        cache = LazyMats(tmp_dir, specs)
        for stem, fn, min_z in builders:
            if only_stems and stem not in only_stems:
                continue
            clear_scene()
            cache.reset()
            objs = fn(cache)
            out_glb = models_dir / f"{stem}.glb"
            bmin, bmax = export_odyssey_glb(objs, out_glb, target_min_z=min_z)
            sx, sy, sz = bmax[0] - bmin[0], bmax[1] - bmin[1], bmax[2] - bmin[2]
            kb = out_glb.stat().st_size / 1024.0
            print(
                f"  [BUILT] {out_glb.name:28s} ({kb:6.1f} KB) | "
                f"size=({sx:5.2f}, {sy:5.2f}, {sz:5.2f}) | "
                f"min=({bmin[0]:+5.2f},{bmin[1]:+5.2f},{bmin[2]:+5.2f}) "
                f"max=({bmax[0]:+5.2f},{bmax[1]:+5.2f},{bmax[2]:+5.2f})"
            )


def main() -> None:
    argv = sys.argv[sys.argv.index("--") + 1 :] if "--" in sys.argv else sys.argv[1:]
    ap = argparse.ArgumentParser(
        description="Build Wave 7B Track 11 Harbinger 152har Diplomat Suite GLBs, verify MDL+WOK clearances, and emit TOML."
    )
    ap.add_argument("--pack-dir", type=Path, default=None, help="Target worktree pack/ directory.")
    ap.add_argument("--only", type=str, default="", help="Comma-separated stems to build.")
    ap.add_argument("--kotor-dir", type=Path, default=DEFAULT_KOTOR_DIR, help="Retail KOTOR II install directory.")
    ap.add_argument(
        "--check-mdl-clearances",
        action="store_true",
        help="Verify all placements against actual retail 152har .mdl triangles, .wok walkmesh, and .git objects.",
    )
    ap.add_argument("--emit-toml", type=Path, default=None, help="Write pure-ASCII TOML fragment to path.")
    args = ap.parse_args(argv)

    if args.pack_dir is not None and not (args.check_mdl_clearances and "bpy" not in sys.modules):
        only = {s.strip() for s in args.only.split(",") if s.strip()} if args.only else None
        build_all_glbs(args.pack_dir, only_stems=only)

    if args.check_mdl_clearances or args.emit_toml is not None:
        rc, resolved = resolve_floor_offsets(
            args.kotor_dir,
            pack_dir=args.pack_dir,
            strict_check=args.check_mdl_clearances,
        )
        if rc != 0:
            sys.exit(rc)
        if args.emit_toml is not None:
            toml_text = emit_toml_text(resolved)
            args.emit_toml.parent.mkdir(parents=True, exist_ok=True)
            args.emit_toml.write_text(toml_text, encoding="ascii")
            print(f"[OK] Wrote pure-ASCII TOML fragment ({len(resolved)} entries): {args.emit_toml}")


if __name__ == "__main__":
    main()
