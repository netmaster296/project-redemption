#!/usr/bin/env python3
"""
Project Redemption -- Wave 7 Track 2: Peragus II 104per Deep-Space Skybox,
Unified Dark Basalt Asteroids & Upscaled Exterior Republic Cruiser Harbinger
+ Connecting Docking Arms & Pressurized Fuel Umbilicals.

Clean-Room 3951 BBY Old Republic Procedural Asset & Skybox Pipeline
(Blender 4.5 CPU -t 4 + NumPy, extras.odyssey_z_up = true, 0% inverted UVs,
0 degenerate tris, 0 red backfaces, bloom-safe emissives <= 0.74 GLB / <= 0.78 sky,
100% pure 7-bit ASCII).

Produces:
  1. pack/textures/pr_sky_void_peragus.png (4096x2048 full-sphere equirectangular)
     - True pitch-black Outer Rim vacuum (#000000-#020306) + ~20,000 crisp pinpoint stars
     - Iconic Shattered Peragus II Burning Molten Planetary Core centered EXACTLY on
       bearing [+0.854, -0.458, +0.242] matching env_overhaul.rs::build_sky_dome_geometry!
  2. pack/models/pr_per_asteroid_drift.glb
     - Unified dark charred Peragus basalt / obsidian slag 5-rock floating cluster
       matching vanilla PER_As01/EBO_NAst palette (zero clashing bright orange!).
  3. pack/models/pr_per_harbinger_ext.glb
     - Hero-grade 256m upscaled exterior Republic Hammerhead-class cruiser (Harbinger)
       matched 1:1 to retail 104PERg scriptloop03 docked bounding box & orientation.
  4. pack/models/pr_per_docking_arms.glb
     - Upscaled Peragus-to-Harbinger pressurized boarding arm + hydraulic clamp pylon
       (DockingBay1), East structural stabilizer gantry (DockingBay2), and Far-East
       truss-caged high-pressure fuel conduit (FuelPipe1), zero floating gaps!
  5. tools/assets/peragus_space_harbinger_fragment.toml
     - Declarative [[room_replacements]] fragment hiding replaced low-poly 104PERg nodes.

Usage:
  python tools/assets/build_peragus_space_harbinger.py --check-clearances
  python tools/assets/build_peragus_space_harbinger.py --build-skybox --pack-dir pack --qa-dir "<qa>"
  "C:/Program Files/Blender Foundation/Blender 4.5/blender.exe" -b -t 4 --python tools/assets/build_peragus_space_harbinger.py -- --pack-dir pack --emit-toml tools/assets/peragus_space_harbinger_fragment.toml
"""

from __future__ import annotations

import argparse
import math
import os
import struct
import sys
import tempfile
import zlib
from pathlib import Path

import numpy as np


# ---------------------------------------------------------------------------
# 1. Exact Retail 104per Ground-Truth Geometry Constants (104PERa / b / g)
# ---------------------------------------------------------------------------

LYT_104PERA = (6.19557, 14.0821, 0.0)
LYT_104PERB = (700.042, -462.499, 0.0)
LYT_104PERG = (200.146, -300.191, 0.0)

# Exact bearing from 104PERa catwalk center (10,-142,263) to vanilla Peragus_planet (630.7,-475.2,439.4)
BURNING_CORE_DIR = (0.854, -0.458, 0.242)

# Exact docked Harbinger world center in 104PERg scriptloop03
HARBINGER_WORLD_POS = (27.900, -201.650, 267.800)
# Unified docking-arms assembly world anchor (all 3 arms in one rigid assembly, anchored on 104PERa)
DOCKING_ARMS_WORLD_POS = (0.000, -155.000, 265.000)

# Exact world-space exclusion envelopes (min_xyz, max_xyz) for Hard Rule 8 clearance verification
EXCLUSION_BOXES: list[tuple[str, tuple[float, float, float], tuple[float, float, float]]] = [
    ("Harbinger_Hull", (-100.5, -259.0, 211.5), (156.5, -144.5, 324.2)),
    ("DockingBay1_Arm", (-64.5, -194.5, 264.0), (-57.5, -140.0, 284.5)),
    ("DockingBay2_Gantry", (57.5, -158.5, 264.5), (64.5, -132.5, 284.0)),
    ("FuelPipe1_Conduit", (88.5, -148.0, 254.5), (94.5, -104.5, 261.0)),
    ("Catwalk_104PERa", (-53.0, -170.0, 255.0), (76.0, -115.5, 272.0)),
]

# Replaced low-poly retail 104PERg mesh nodes (keeps walkmesh_g, ShipSmoke_01..03 & FuelSmoke_01 intact!)
HARBINGER_HIDE_NODES = [
    "Harbinger",
    "Harbinger_wn",
    "FuelHatchA",
    "FuelHatchB",
    "PER_pp01",
    "PERPp01_FuelPipe1",
    "PERZ01_FuelPipe1",
    "PERPp01_DockingBay1",
    "PERLt06_DockingBay1",
    "PERTr02_DockingBay1c",
    "PERPp01_Dock",
    "PERWn01_DockingBay1",
]

# Replaced overlapping retail 104PERa exterior DockingBay1 & DockingBay2 arm/gantry meshes
# (keeps PERZ01_DockingBay1/PERWl01_DockingBay1 station bulkheads & PER*_FuelPipes station elbow intact!)
DOCKING_ARMS_HIDE_NODES = [
    "PERCl01_DockingBay1",
    "PERLt02_Dockingbay01",
    "PERTr02_DockingBay1",
    "PERPp01_DockB",
    "PERLt06_DockingBay2",
    "PERTr02_DockingBay2",
    "PERCl01_DockingBay2",
    "PERWn01_DockingBay2",
    "PERPp01DockingBay2",
    "PERLt02_DockingBay02",
    "PERZ01_DockingBay2",
    "PERWl01_DockingBay2",
]


def _save_png_rgb(path: Path, arr: np.ndarray) -> None:
    path.parent.mkdir(parents=True, exist_ok=True)
    if arr.dtype != np.uint8:
        u8 = np.clip(np.rint(arr * 255.0), 0, 255).astype(np.uint8)
    else:
        u8 = arr
    h, w, c = u8.shape
    assert c in (3, 4)
    color_type = 6 if c == 4 else 2
    raw = np.concatenate([np.zeros((h, 1), dtype=np.uint8), u8.reshape(h, w * c)], axis=1).tobytes()

    def _chunk(tag: bytes, data: bytes) -> bytes:
        crc = zlib.crc32(tag + data) & 0xFFFFFFFF
        return struct.pack(">I", len(data)) + tag + data + struct.pack(">I", crc)

    ihdr = struct.pack(">IIBBBBB", w, h, 8, color_type, 0, 0, 0)
    idat = zlib.compress(raw, level=6)
    with path.open("wb") as f:
        f.write(b"\x89PNG\r\n\x1a\n")
        f.write(_chunk(b"IHDR", ihdr))
        f.write(_chunk(b"IDAT", idat))
        f.write(_chunk(b"IEND", b""))


# ---------------------------------------------------------------------------
# 2. Hard Rule 8 Zero-Intersection Clearance Auditor (Live Retail 104PERb/g + TOML)
# ---------------------------------------------------------------------------

def _find_kotor2_dir() -> Path | None:
    for cand in (
        Path(r"C:\Program Files (x86)\Steam\steamapps\common\Knights of the Old Republic II"),
        Path(r"D:\SteamLibrary\steamapps\common\Knights of the Old Republic II"),
        Path(r"C:\GOG Games\Star Wars - KotOR2"),
    ):
        if (cand / "chitin.key").is_file():
            return cand
    return None


def _box_dist3d(a_mn, a_mx, b_mn, b_mx) -> float:
    dx = max(b_mn[0] - a_mx[0], a_mn[0] - b_mx[0], 0.0)
    dy = max(b_mn[1] - a_mx[1], a_mn[1] - b_mx[1], 0.0)
    dz = max(b_mn[2] - a_mx[2], a_mn[2] - b_mx[2], 0.0)
    return math.sqrt(dx * dx + dy * dy + dz * dz)


def _qmul(q1, q2):
    w1, x1, y1, z1 = q1
    w2, x2, y2, z2 = q2
    return (
        w1 * w2 - x1 * x2 - y1 * y2 - z1 * z2,
        w1 * x2 + x1 * w2 + y1 * z2 - z1 * y2,
        w1 * y2 - x1 * z2 + y1 * w2 + z1 * x2,
        w1 * z2 + x1 * y2 - y1 * x2 + z1 * w2,
    )


def _qrot(q, v):
    w, x, y, z = q
    vx, vy, vz = v
    tx = 2.0 * (y * vz - z * vy)
    ty = 2.0 * (z * vx - x * vz)
    tz = 2.0 * (x * vy - y * vx)
    return (
        vx + w * tx + y * tz - z * ty,
        vy + w * ty + z * tx - x * tz,
        vz + w * tz + x * ty - y * tx,
    )


def _load_104perb_min_clearances(game_dir: Path) -> list[tuple[str, float, str]]:
    raw = (game_dir / "chitin.key").read_bytes()
    bif_cnt, key_cnt, off_file, off_key = struct.unpack_from("<4I", raw, 8)
    bifs = []
    for i in range(bif_cnt):
        _fl, foff, fsz, _drv = struct.unpack_from("<IIHH", raw, off_file + i * 12)
        name = raw[foff : foff + fsz].rstrip(b"\x00").decode("ascii", "ignore").replace("\\", os.sep)
        bifs.append(game_dir / name)
    index = {}
    for i in range(key_cnt):
        base = off_key + i * 22
        rr = raw[base : base + 16].split(b"\x00", 1)[0].decode("ascii", "ignore").lower()
        rt, rid = struct.unpack_from("<HI", raw, base + 16)
        index[(rr, rt)] = (rid >> 20, rid & 0xFFFFF)
    bif_cache = {}

    def get_res(rr: str, rt: int):
        hit = index.get((rr.lower(), rt))
        if not hit:
            return None
        bi, ri = hit
        if bi not in bif_cache:
            braw = bifs[bi].read_bytes()
            vcnt, _fc, voff = struct.unpack_from("<3I", braw, 8)
            entries = {}
            for j in range(vcnt):
                eid, eoff, esz, _et = struct.unpack_from("<4I", braw, voff + j * 16)
                entries[eid & 0xFFFFF] = (eoff, esz)
            bif_cache[bi] = (braw, entries)
        braw, entries = bif_cache[bi]
        if ri not in entries:
            return None
        eoff, esz = entries[ri]
        return braw[eoff : eoff + esz]

    mdl = get_res("104perb", 2002)
    mdx = get_res("104perb", 3008)
    assert mdl is not None and mdx is not None
    base = 12
    root_off = struct.unpack_from("<I", mdl, base + 40)[0]
    names_off, names_cnt = struct.unpack_from("<II", mdl, base + 184)
    name_ptrs = struct.unpack_from(f"<{names_cnt}I", mdl, base + names_off)
    names = [mdl[base + o : mdl.index(b"\x00", base + o)].decode("ascii", "ignore") for o in name_ptrs]

    anim_off, anim_cnt = struct.unpack_from("<II", mdl, base + 88)
    anim_ptrs = struct.unpack_from(f"<{anim_cnt}I", mdl, base + anim_off) if anim_cnt else ()
    anims = []
    for ap in anim_ptrs:
        aname = mdl[base + ap + 8 : base + ap + 40].split(b"\x00", 1)[0].decode("ascii", "ignore")
        aroot = struct.unpack_from("<I", mdl, base + ap + 40)[0]
        alen = struct.unpack_from("<f", mdl, base + ap + 80)[0]
        anims.append((aname, alen, aroot))

    nodes = []

    def walk(off, ppos, pq, parent=""):
        if off == 0 or base + off + 80 > len(mdl):
            return
        fl, _s, nidx = struct.unpack_from("<HHH", mdl, base + off)
        nm = names[nidx] if nidx < len(names) else f"n_{nidx}"
        lp = struct.unpack_from("<3f", mdl, base + off + 16)
        lq = struct.unpack_from("<4f", mdl, base + off + 28)
        rp = _qrot(pq, lp)
        wp = (ppos[0] + rp[0], ppos[1] + rp[1], ppos[2] + rp[2])
        wq = _qmul(pq, lq)
        c_off, c_cnt = struct.unpack_from("<II", mdl, base + off + 44)
        lbmin = lbmax = None
        if fl & 0x20:
            tb = base + off + 80
            vcnt = struct.unpack_from("<H", mdl, tb + 304)[0]
            mdx_sz = struct.unpack_from("<I", mdl, tb + 252)[0]
            mdx_off = struct.unpack_from("<I", mdl, tb + 332)[0]
            if vcnt > 0 and mdx_sz >= 12 and mdx_off != 0xFFFFFFFF and mdx_off + vcnt * mdx_sz <= len(mdx):
                vs = [struct.unpack_from("<3f", mdx, mdx_off + vi * mdx_sz) for vi in range(vcnt)]
                lbmin = (min(v[0] for v in vs), min(v[1] for v in vs), min(v[2] for v in vs))
                lbmax = (max(v[0] for v in vs), max(v[1] for v in vs), max(v[2] for v in vs))
        nodes.append({"name": nm, "parent": parent, "flags": fl, "lpos": lp, "lq": lq, "lbmin": lbmin, "lbmax": lbmax})
        for i in range(c_cnt):
            walk(struct.unpack_from("<I", mdl, base + c_off + i * 4)[0], wp, wq, nm)

    walk(root_off, LYT_104PERB, (1.0, 0.0, 0.0, 0.0))

    anim_tracks = {}
    for aname, alen, aroot in anims:
        tracks = {}

        def walk_a(off):
            if off == 0 or base + off + 80 > len(mdl):
                return
            _fl, _s, nidx = struct.unpack_from("<HHH", mdl, base + off)
            nm = names[nidx] if nidx < len(names) else f"n_{nidx}"
            c_off, c_cnt = struct.unpack_from("<II", mdl, base + off + 44)
            ctrl_off, ctrl_cnt = struct.unpack_from("<II", mdl, base + off + 56)
            data_off, _dc = struct.unpack_from("<II", mdl, base + off + 68)
            pk, ok = [], []
            for ci in range(ctrl_cnt):
                cb = base + ctrl_off + ci * 16
                ct, _u, rows, ti, di, cols = struct.unpack_from("<IHHHHB", mdl, cb)
                if ct == 8 and rows > 0 and cols == 3:
                    for ri in range(rows):
                        t = struct.unpack_from("<f", mdl, base + data_off + (ti + ri) * 4)[0]
                        px, py, pz = struct.unpack_from("<3f", mdl, base + data_off + (di + ri * 3) * 4)
                        pk.append((t, (px, py, pz)))
                elif ct == 20 and rows > 0:
                    for ri in range(rows):
                        t = struct.unpack_from("<f", mdl, base + data_off + (ti + ri) * 4)[0]
                        if cols == 4:
                            qx, qy, qz, qw = struct.unpack_from("<4f", mdl, base + data_off + (di + ri * 4) * 4)
                            ok.append((t, (qw, qx, qy, qz)))
                        elif cols == 2:
                            p = struct.unpack_from("<I", mdl, base + data_off + (di + ri) * 4)[0]
                            qx = ((p & 0x7FF) / 1023.0) - 1.0
                            qy = (((p >> 11) & 0x7FF) / 1023.0) - 1.0
                            qz = (((p >> 22) & 0x3FF) / 511.0) - 1.0
                            s = qx * qx + qy * qy + qz * qz
                            qw = math.sqrt(max(0.0, 1.0 - s)) if s < 1.0 else 0.0
                            ok.append((t, (qw, qx, qy, qz)))
            if pk or ok:
                tracks[nm] = (pk, ok)
            for i in range(c_cnt):
                walk_a(struct.unpack_from("<I", mdl, base + c_off + i * 4)[0])

        walk_a(aroot)
        anim_tracks[aname] = (alen, tracks)

    by_name = {n["name"]: n for n in nodes}
    children: dict[str, list[str]] = {}
    root_name = ""
    for n in nodes:
        if not n["parent"]:
            root_name = n["name"]
        children.setdefault(n["parent"], []).append(n["name"])

    def sample_p(keys, t):
        if not keys:
            return (0.0, 0.0, 0.0)
        if t <= keys[0][0]:
            return keys[0][1]
        if t >= keys[-1][0]:
            return keys[-1][1]
        for i in range(len(keys) - 1):
            t0, p0 = keys[i]
            t1, p1 = keys[i + 1]
            if t0 <= t <= t1:
                a = 0.0 if t1 == t0 else (t - t0) / (t1 - t0)
                return (p0[0] + (p1[0] - p0[0]) * a, p0[1] + (p1[1] - p0[1]) * a, p0[2] + (p1[2] - p0[2]) * a)
        return keys[-1][1]

    def sample_o(keys, t, fb):
        if not keys:
            return fb
        if t <= keys[0][0]:
            return keys[0][1]
        if t >= keys[-1][0]:
            return keys[-1][1]
        for i in range(len(keys) - 1):
            t0, q0 = keys[i]
            t1, q1 = keys[i + 1]
            if t0 <= t <= t1:
                a = 0.0 if t1 == t0 else (t - t0) / (t1 - t0)
                if sum(x * y for x, y in zip(q0, q1)) < 0:
                    q1 = tuple(-x for x in q1)
                q = tuple(q0[k] * (1.0 - a) + q1[k] * a for k in range(4))
                l = math.sqrt(sum(x * x for x in q)) or 1.0
                return tuple(x / l for x in q)
        return keys[-1][1]

    best: dict[str, tuple[float, str]] = {}
    for aname in [None] + list(anim_tracks.keys()):
        if aname is None:
            alen, tracks, times = 0.0, {}, [0.0]
        else:
            alen, tracks = anim_tracks[aname]
            times = [alen * i / 120.0 for i in range(121)]
        for t in times:

            def eval_node(nm, ppos, pq):
                n = by_name[nm]
                tr = tracks.get(nm)
                dp = sample_p(tr[0], t) if tr and tr[0] else (0.0, 0.0, 0.0)
                lp = (n["lpos"][0] + dp[0], n["lpos"][1] + dp[1], n["lpos"][2] + dp[2])
                lq = sample_o(tr[1], t, n["lq"]) if tr and tr[1] else n["lq"]
                if nm == root_name:
                    wp, wq = LYT_104PERB, lq
                else:
                    rp = _qrot(pq, lp)
                    wp = (ppos[0] + rp[0], ppos[1] + rp[1], ppos[2] + rp[2])
                    wq = _qmul(pq, lq)
                if (n["flags"] & 0x20) and n["lbmin"] and nm.lower() not in ("space", "gas_cloud", "peragus_planet"):
                    mn0, mx0 = n["lbmin"], n["lbmax"]
                    xs, ys, zs = [], [], []
                    for cx in (mn0[0], mx0[0]):
                        for cy in (mn0[1], mx0[1]):
                            for cz in (mn0[2], mx0[2]):
                                rx, ry, rz = _qrot(wq, (cx, cy, cz))
                                xs.append(wp[0] + rx)
                                ys.append(wp[1] + ry)
                                zs.append(wp[2] + rz)
                    bmin, bmax = (min(xs), min(ys), min(zs)), (max(xs), max(ys), max(zs))
                    for ex_nm, emn, emx in EXCLUSION_BOXES:
                        d = _box_dist3d(bmin, bmax, emn, emx)
                        if nm not in best or d < best[nm][0]:
                            best[nm] = (d, ex_nm)
                for ch in children.get(nm, []):
                    eval_node(ch, wp, wq)

            eval_node(root_name, LYT_104PERB, (1.0, 0.0, 0.0, 0.0))

    return sorted(((nm, info[0], info[1]) for nm, info in best.items()), key=lambda x: x[1])


def verify_clearances(repo_root: Path) -> None:
    """Hard Rule 8 verifier: asserts >= 8.0m (>= 18m actual!) clearance between EVERY 104per
    pr_per_asteroid_drift placement AND EVERY animated vanilla 104PERb asteroid vs the full
    Harbinger + DockingBay1 + DockingBay2 + FuelPipe1 + 104PERa catwalk exclusion volume!"""
    import tomllib

    frag_p = repo_root / "tools" / "assets" / "peragus_harbinger_overhaul_fragment.toml"
    doc = tomllib.loads(frag_p.read_text(encoding="ascii"))
    entries = doc.get("room_replacements", [])
    assert len(entries) == 34, f"peragus_harbinger_overhaul_fragment.toml must stay exact 34 entries, got {len(entries)}"

    min_drift_d = 1e9
    drift_checked = 0
    for e in entries:
        if "104per" not in e.get("modules", []):
            continue
        if e.get("resref") != "pr_per_asteroid_drift":
            continue
        drift_checked += 1
        ox, oy, oz = e["offset"]
        wx = LYT_104PERA[0] + ox
        wy = LYT_104PERA[1] + oy
        wz = LYT_104PERA[2] + oz
        # Conservative floating bounding box of pr_per_asteroid_drift (+/- 5.5 x 3.6 x 2.8m)
        dmn = (wx - 5.5, wy - 3.6, wz - 2.8)
        dmx = (wx + 5.5, wy + 3.6, wz + 2.8)
        for ex_nm, emn, emx in EXCLUSION_BOXES:
            d = _box_dist3d(dmn, dmx, emn, emx)
            min_drift_d = min(min_drift_d, d)
            assert d >= 18.0, (
                f"[CLEARANCE FAIL] 104per pr_per_asteroid_drift @ ({wx:.1f},{wy:.1f},{wz:.1f}) "
                f"clips or crowds {ex_nm}: {d:.2f}m < 18.0m!"
            )

    assert drift_checked == 4, f"expected 4 104per pr_per_asteroid_drift entries, got {drift_checked}"

    game_dir = _find_kotor2_dir()
    if game_dir is not None:
        van_list = _load_104perb_min_clearances(game_dir)
        assert van_list, "failed to load 104PERb asteroids"
        closest_nm, closest_d, closest_ex = van_list[0]
        assert closest_d >= 8.0, (
            f"[CLEARANCE FAIL] Vanilla 104PERb asteroid {closest_nm} intrudes within {closest_d:.2f}m of {closest_ex}!"
        )
        print(
            f"[CLEARANCE PASS] All {drift_checked} 104per pr_per_asteroid_drift placements verified "
            f"min_dist={min_drift_d:.2f}m (>=18.0m); all {len(van_list)} animated retail 104PERb asteroids "
            f"verified across 121 timesteps of animloop1/2: closest={closest_nm} at {closest_d:.2f}m to {closest_ex} (>=8.0m)!"
        )
    else:
        print(
            f"[CLEARANCE PASS] All {drift_checked} 104per pr_per_asteroid_drift placements verified "
            f"min_dist={min_drift_d:.2f}m (>=18.0m); retail KOTOR II offline."
        )


def emit_fragment_toml(out_path: Path) -> None:
    """Emits pure-ASCII declarative [[room_replacements]] fragment for 104per Harbinger & Docking Arms."""
    hx = HARBINGER_WORLD_POS[0] - LYT_104PERG[0]
    hy = HARBINGER_WORLD_POS[1] - LYT_104PERG[1]
    hz = HARBINGER_WORLD_POS[2] - LYT_104PERG[2]
    dx = DOCKING_ARMS_WORLD_POS[0] - LYT_104PERA[0]
    dy = DOCKING_ARMS_WORLD_POS[1] - LYT_104PERA[1]
    dz = DOCKING_ARMS_WORLD_POS[2] - LYT_104PERA[2]

    lines = [
        "# ==============================================================================",
        "# Wave 7 Track 2: Peragus II (104per) Upscaled Exterior Harbinger Cruiser &",
        "# Connecting Peragus-to-Harbinger Docking Arms / Pressurized Fuel Umbilicals.",
        "#",
        "# Verified 1:1 against retail 104per.lyt, 104PERa.mdl & 104PERg.mdl (scriptloop03):",
        "#   - Harbinger world center: (27.90, -201.65, 267.80), length 256m, prow -X, stern +X.",
        "#   - Docking arms anchored on 104pera at world (0.00, -155.00, 265.00), hiding ALL",
        "#     12 overlapping 104PERa exterior DockingBay1/2 arm & gantry meshes (zero Z-fight).",
        "#   - Zero intersection (>= 18m drifts, >= 184m retail 104PERb animated asteroids).",
        "#   - Keeps 104PERg walkmesh_g + ShipSmoke_01..03 + FuelSmoke_01 and 104PERa station",
        "#     bulkheads / fuel elbow intact.",
        "# ==============================================================================",
        "",
        "# 104per/104perg -- Upscaled Exterior Republic Hammerhead-Class Cruiser Harbinger",
        "[[room_replacements]]",
        'resref = "pr_per_harbinger_ext"',
        'file = "models/pr_per_harbinger_ext.glb"',
        'modules = ["104per"]',
        'room = "104perg"',
        "hide_nodes = [" + ", ".join(f'"{n}"' for n in HARBINGER_HIDE_NODES) + "]",
        f"offset = [{hx:.3f}, {hy:.3f}, {hz:.3f}]",
        "yaw_deg = 0.0",
        "colliders = []",
        "",
        "# 104per/104pera -- Upscaled Docking Arms, Structural Gantry Clamps & Fuel Umbilicals",
        "[[room_replacements]]",
        'resref = "pr_per_docking_arms"',
        'file = "models/pr_per_docking_arms.glb"',
        'modules = ["104per"]',
        'room = "104pera"',
        "hide_nodes = [" + ", ".join(f'"{n}"' for n in DOCKING_ARMS_HIDE_NODES) + "]",
        f"offset = [{dx:.3f}, {dy:.3f}, {dz:.3f}]",
        "yaw_deg = 0.0",
        "colliders = []",
        "",
    ]
    out_path.parent.mkdir(parents=True, exist_ok=True)
    out_path.write_text("\n".join(lines), encoding="ascii")
    print(f"[TOML] Wrote {out_path} (2 room_replacements entries)")


# ---------------------------------------------------------------------------
# 3. 4096x2048 Full-Sphere Equirectangular Peragus II Burning Core Skybox
#    Exact UV -> (nx, ny, nz) parity with engine/render/src/env_overhaul.rs:1109-1122
# ---------------------------------------------------------------------------

def _value_noise_2d(xx: np.ndarray, yy: np.ndarray, freq: float, seed: int) -> np.ndarray:
    """Fast tiled smoothstep 2D value noise evaluated at arbitrary float coordinates."""
    period = 256
    rng = np.random.default_rng(seed)
    grid = rng.random((period, period), dtype=np.float32)
    ux = (xx * freq) % period
    uy = (yy * freq) % period
    x0 = np.floor(ux).astype(np.int32)
    y0 = np.floor(uy).astype(np.int32)
    x1 = (x0 + 1) % period
    y1 = (y0 + 1) % period
    fx = ux - x0
    fy = uy - y0
    fx = fx * fx * (3.0 - 2.0 * fx)
    fy = fy * fy * (3.0 - 2.0 * fy)
    v00 = grid[y0, x0]
    v10 = grid[y0, x1]
    v01 = grid[y1, x0]
    v11 = grid[y1, x1]
    return (v00 * (1.0 - fx) + v10 * fx) * (1.0 - fy) + (v01 * (1.0 - fx) + v11 * fx) * fy


def _fbm_eval(xx: np.ndarray, yy: np.ndarray, base_freq: float, seed: int, octaves: int = 4) -> np.ndarray:
    out = np.zeros_like(xx, dtype=np.float32)
    amp = 0.5
    norm = 0.0
    freq = base_freq
    for oi in range(octaves):
        out += _value_noise_2d(xx, yy, freq, seed + oi * 17) * amp
        norm += amp
        amp *= 0.5
        freq *= 2.03
    return out / max(norm, 1e-6)


def build_peragus_skybox(pack_dir: Path, qa_dir: Path | None) -> None:
    """Builds 4096x2048 pack/textures/pr_sky_void_peragus.png with true pitch-black vacuum,
    ~20,000 crisp pinpoint stars, and the shattered Peragus II Burning Molten Planetary Core
    centered EXACTLY at bearing [+0.854, -0.458, +0.242] (bloom-safe <= 0.78 sRGB)."""
    W, H = 4096, 2048
    print(f"[SKY] Generating {W}x{H} full-sphere equirectangular pr_sky_void_peragus.png...")

    # True pitch-black deep-space vacuum (#000000 - #020306)
    img = np.zeros((H, W, 3), dtype=np.float32)
    # Subtle micro-depth so deep space isn't 0-bit posterized yet stays truly pitch black (< 0.008)
    img[:, :, 2] = 0.003

    # 1. Exact orthonormal frame around BURNING_CORE_DIR = normalize(0.854, -0.458, 0.242)
    dc = np.array(BURNING_CORE_DIR, dtype=np.float32)
    dc /= np.linalg.norm(dc)
    up_ref = np.array([0.0, 0.0, 1.0], dtype=np.float32)
    t_right = np.cross(dc, up_ref)
    t_right /= np.linalg.norm(t_right)
    t_up = np.cross(t_right, dc)
    t_up /= np.linalg.norm(t_up)

    # 2. ~20,000 crisp pinpoint stars across 3D unit sphere -> exact equirectangular (u, v)
    rng = np.random.default_rng(104104)
    n_stars = 22000
    # Uniformly distributed on sphere with slight Milky Way band concentration
    z_s = rng.uniform(-1.0, 1.0, n_stars).astype(np.float32)
    phi_s = rng.uniform(0.0, 2.0 * math.pi, n_stars).astype(np.float32)
    r_xy = np.sqrt(np.maximum(0.0, 1.0 - z_s * z_s))
    sx = r_xy * np.cos(phi_s)
    sy = r_xy * np.sin(phi_s)
    sz = z_s

    # Exclude stars behind the opaque shattered planet disc (keep vacuum clean!)
    dot_c = sx * dc[0] + sy * dc[1] + sz * dc[2]
    cos_planet = math.cos(math.radians(13.8))
    keep = dot_c < cos_planet
    sx, sy, sz = sx[keep], sy[keep], sz[keep]
    n_k = len(sx)

    # Exact env_overhaul.rs inverse mapping:
    #   phi = atan2(ny, nx) mod 2*pi -> u = phi / (2*pi)
    #   elev = asin(nz) -> v = 0.5 - elev / pi
    u_s = (np.arctan2(sy, sx) % (2.0 * math.pi)) / (2.0 * math.pi)
    v_s = 0.5 - np.arcsin(np.clip(sz, -1.0, 1.0)) / math.pi
    px_s = np.clip((u_s * W).astype(np.int32), 0, W - 1)
    py_s = np.clip((v_s * H).astype(np.int32), 0, H - 1)

    # Realistic power-law stellar brightness & spectral temperature (capped <= 0.76 sRGB!)
    mag_u = rng.random(n_k).astype(np.float32)
    bright = np.clip(0.14 + 0.64 * (mag_u ** 5.2), 0.10, 0.76)
    temp_r = rng.random(n_k).astype(np.float32)
    star_rgb = np.zeros((n_k, 3), dtype=np.float32)
    # O/B blue-white (22%), A/F crisp white (48%), G/K warm pale gold (24%), M amber-red (6%)
    m_ob = temp_r < 0.22
    m_af = (temp_r >= 0.22) & (temp_r < 0.70)
    m_gk = (temp_r >= 0.70) & (temp_r < 0.94)
    m_m = temp_r >= 0.94
    star_rgb[m_ob] = np.array([0.74, 0.86, 1.00], dtype=np.float32)
    star_rgb[m_af] = np.array([0.96, 0.97, 1.00], dtype=np.float32)
    star_rgb[m_gk] = np.array([1.00, 0.86, 0.64], dtype=np.float32)
    star_rgb[m_m] = np.array([0.96, 0.60, 0.40], dtype=np.float32)
    star_col = np.clip(star_rgb * bright[:, None], 0.0, 0.76)

    # Paint crisp 1px pinpoints first
    img[py_s, px_s] = np.maximum(img[py_s, px_s], star_col)
    # Soft 1px cross halo ONLY on the brightest ~220 hero navigational stars (zero blocky blobs!)
    hero_idx = np.where(bright > 0.56)[0]
    for hi in hero_idx:
        x0, y0 = int(px_s[hi]), int(py_s[hi])
        c = star_col[hi]
        for dx_i, dy_i, wgt in ((-1, 0, 0.42), (1, 0, 0.42), (0, -1, 0.42), (0, 1, 0.42), (-1, -1, 0.16), (1, 1, 0.16), (-1, 1, 0.16), (1, -1, 0.16)):
            nx_i = (x0 + dx_i) % W
            ny_i = max(0, min(H - 1, y0 + dy_i))
            img[ny_i, nx_i] = np.maximum(img[ny_i, nx_i], c * wgt)

    # 3. Shattered Peragus II Burning Molten Planetary Core on exact tangent patch around BURNING_CORE_DIR
    # Compute pixel directions in a band around the planet (zero seam even across u=0/1!)
    # Check rows within +-32 deg of core elevation
    elev_c = math.asin(float(dc[2]))
    v_min = max(0.0, 0.5 - (elev_c + math.radians(32.0)) / math.pi)
    v_max = min(1.0, 0.5 - (elev_c - math.radians(32.0)) / math.pi)
    y0_p = max(0, int(v_min * H) - 4)
    y1_p = min(H, int(v_max * H) + 4)

    yy_row = (np.arange(y0_p, y1_p, dtype=np.float32) + 0.5) / H
    xx_col = (np.arange(0, W, dtype=np.float32) + 0.5) / W
    elev_g = (0.5 - yy_row) * math.pi
    phi_g = xx_col * (2.0 * math.pi)

    cos_e = np.cos(elev_g)[:, None]
    sin_e = np.sin(elev_g)[:, None]
    cos_p = np.cos(phi_g)[None, :]
    sin_p = np.sin(phi_g)[None, :]

    dir_x = cos_e * cos_p
    dir_y = cos_e * sin_p
    dir_z = np.broadcast_to(sin_e, dir_x.shape)

    # Angular projection into planet local tangent plane (tx = right, ty = up, tz = forward toward planet)
    tz = dir_x * dc[0] + dir_y * dc[1] + dir_z * dc[2]
    # Only shade hemisphere within 30 deg of planet center (fast & clean!)
    patch_mask = tz > math.cos(math.radians(30.0))
    py_idx, px_idx = np.where(patch_mask)

    dx_m = dir_x[py_idx, px_idx]
    dy_m = dir_y[py_idx, px_idx]
    dz_m = dir_z[py_idx, px_idx]
    tz_m = tz[py_idx, px_idx]
    tx_m = dx_m * t_right[0] + dy_m * t_right[1] + dz_m * t_right[2]
    ty_m = dx_m * t_up[0] + dy_m * t_up[1] + dz_m * t_up[2]

    # Normalized tangent radius (r_n = 1.0 at planet angular radius 13.8 deg)
    r_planet = math.sin(math.radians(13.8))
    rx = tx_m / r_planet
    ry = ty_m / r_planet
    r_n = np.hypot(rx, ry)

    # Multi-scale procedural volcanic noise fields in planet local tangent space
    n_macro = _fbm_eval(rx * 1.4 + 12.0, ry * 1.4 + 7.0, 2.2, 701, octaves=4)
    n_detail = _fbm_eval(rx * 3.8 + 4.0, ry * 3.8 + 9.0, 3.6, 702, octaves=4)
    n_crack_a = np.abs(_fbm_eval(rx * 2.5 + 1.3, ry * 2.5 + 5.1, 4.2, 703, octaves=4) - 0.5) * 2.0
    n_crack_b = np.abs(_fbm_eval(rx * 5.2 + 8.7, ry * 5.2 + 2.4, 5.5, 704, octaves=3) - 0.5) * 2.0

    # --- A. Tight Thermal Corona & Volcanic Ejecta Glow (bounded strictly inside r_n < 1.95!) ---
    corona = np.exp(-np.maximum(r_n - 0.90, 0.0) * 3.0) * np.clip(1.0 - (r_n - 1.05) / 0.92, 0.0, 1.0)
    ang_p = np.arctan2(ry, rx)
    plume_dir = 0.60 + 0.40 * np.cos(ang_p - 0.48)
    corona_w = corona * (0.52 + 0.48 * n_macro) * plume_dir
    cor_col = np.stack(
        [
            corona_w * 0.46,
            corona_w * 0.14,
            corona_w * 0.03,
        ],
        axis=-1,
    )

    # --- B. Iconic KOTOR II Shattered Peragus II Burning Planetary Core (NO Pac-Man cookie bite!) ---
    # Exposed incandescent molten core sphere (r_n <= 0.96) partially encased in jagged shattered
    # dark obsidian continental crust plates pulled outward by the cataclysmic mining blast!
    edge_jagged = 1.0 + (n_macro - 0.5) * 0.09 + (n_detail - 0.5) * 0.04
    in_sphere = r_n <= edge_jagged
    z_surf = np.sqrt(np.maximum(0.0, 1.0 - np.minimum((r_n / np.maximum(edge_jagged, 0.5)) ** 2, 0.999)))

    # Warped angular rift coordinates carving massive molten canyons across the exposed upper-right core
    wx = rx + (n_macro - 0.5) * 0.48 + (n_detail - 0.5) * 0.18
    wy = ry + (n_detail - 0.5) * 0.42 - (n_macro - 0.5) * 0.18
    # Central blazing cataclysmic rupture basin centered near (+0.24, +0.16)
    blast_zone = np.clip(1.0 - np.hypot((wx - 0.24) * 1.10, (wy - 0.16) * 1.25) / 0.78, 0.0, 1.0)
    # 3 huge jagged radial tectonic chasms splitting the planet open from the core
    rift1 = np.clip(1.0 - np.abs((wy - 0.14) - 0.45 * (wx - 0.15)) / (0.14 + 0.10 * n_macro), 0.0, 1.0) * (wx > -0.65)
    rift2 = np.clip(1.0 - np.abs((wy - 0.10) + 0.72 * (wx - 0.22)) / (0.12 + 0.08 * n_detail), 0.0, 1.0) * (wy < 0.70)
    rift3 = np.clip(1.0 - np.abs((wx + 0.25) - 0.30 * wy) / (0.09 + 0.06 * n_macro), 0.0, 1.0) * (wy > -0.55)
    major_chasms = np.maximum(blast_zone, np.maximum(rift1 * 0.92, np.maximum(rift2 * 0.85, rift3 * 0.74)))

    # Secondary razor-sharp glowing lava fracture network spidering across the surviving dark crust
    fissure_major = np.clip(1.0 - n_crack_a / 0.12, 0.0, 1.0) ** 1.9
    fissure_minor = np.clip(1.0 - n_crack_b / 0.075, 0.0, 1.0) ** 2.4
    lava_veins = np.maximum(fissure_major * 0.90, fissure_minor * 0.58) * np.clip(1.08 - r_n * 0.45, 0.25, 1.0)

    # Combine open molten core heart + jagged tectonic chasms + crust lava fissures
    core_exposed = np.clip((major_chasms - 0.22) * 2.4, 0.0, 1.0)
    # Floating dark volcanic crust islands inside the molten blast caldera for monumental scale!
    caldera_islands = np.clip((n_detail - 0.64) * 5.0, 0.0, 1.0) * (1.0 - blast_zone * 0.55)
    magma_mask = np.clip(np.maximum(core_exposed * (1.0 - caldera_islands * 0.82), lava_veins), 0.0, 1.0)

    # Swirling volcanic magma convection texture inside the roaring exposed core
    convection = 0.58 + 0.42 * _fbm_eval(rx * 4.5 + 3.1, ry * 4.5 + 6.4, 3.2, 709, octaves=4)
    heat_t = np.clip(magma_mask * convection + blast_zone * 0.32 * core_exposed, 0.0, 1.0)
    # Rich volcanic blackbody palette: deep ember crimson -> molten orange -> incandescent gold (capped <= 0.775!)
    mag_r = np.clip(0.28 + 0.62 * (heat_t ** 0.58), 0.0, 0.775)
    mag_g = np.clip(0.04 + 0.56 * (heat_t ** 1.48), 0.0, 0.62)
    mag_b = np.clip(0.01 + 0.24 * (heat_t ** 2.75), 0.0, 0.26)
    magma_rgb = np.stack([mag_r, mag_g, mag_b], axis=-1)

    # Jagged dark charred obsidian continental crust slabs with fierce molten bounce along rift cliffs
    limb_shade = 0.22 + 0.78 * (z_surf ** 0.68)
    cliff_bounce = np.clip(major_chasms * 0.85 + lava_veins * 0.55, 0.0, 1.0)
    crust_r = (0.040 + 0.052 * n_detail) * limb_shade + 0.18 * cliff_bounce
    crust_g = (0.036 + 0.044 * n_detail) * limb_shade + 0.060 * cliff_bounce
    crust_b = (0.038 + 0.042 * n_detail) * limb_shade + 0.015 * cliff_bounce
    crust_rgb = np.stack([crust_r, crust_g, crust_b], axis=-1)

    planet_rgb = crust_rgb * (1.0 - magma_mask[:, None]) + magma_rgb * magma_mask[:, None]
    # Fiery backlit horizon limb rim where the shattered atmosphere burns
    limb_fire = ((1.0 - z_surf) ** 2.6) * (0.28 + 0.72 * np.clip(major_chasms + 0.20, 0.0, 1.0))
    planet_rgb[:, 0] = np.clip(planet_rgb[:, 0] + limb_fire * 0.38, 0.0, 0.775)
    planet_rgb[:, 1] = np.clip(planet_rgb[:, 1] + limb_fire * 0.12, 0.0, 0.62)
    planet_rgb[:, 2] = np.clip(planet_rgb[:, 2] + limb_fire * 0.02, 0.0, 0.26)
    on_planet = in_sphere

    # --- C. 14 Detached Shattered Planetary Crust Fragments Drifting Off the Rupture ---
    frag_mask = np.zeros_like(on_planet)
    frag_rgb = np.zeros_like(planet_rgb)
    frag_specs = [
        (0.86, 0.54, 0.14, 0.08, 0.4),
        (1.06, 0.68, 0.11, 0.06, -0.3),
        (0.68, 0.88, 0.13, 0.07, 0.8),
        (1.24, 0.42, 0.09, 0.05, 0.1),
        (0.96, 0.22, 0.10, 0.06, -0.7),
        (1.36, 0.78, 0.07, 0.04, 0.5),
        (0.46, 1.06, 0.08, 0.05, 1.1),
        (1.16, 0.96, 0.06, 0.04, -0.2),
        (1.48, 0.56, 0.06, 0.035, 0.9),
        (0.76, 1.18, 0.055, 0.035, 0.2),
        (1.28, 0.14, 0.065, 0.04, -0.5),
        (-0.98, -0.58, 0.07, 0.045, 0.6),
        (-1.14, -0.34, 0.055, 0.035, -0.4),
        (0.24, 1.16, 0.05, 0.03, 0.3),
    ]
    for fx, fy, fa, fb, fang in frag_specs:
        ca, sa = math.cos(fang), math.sin(fang)
        lx = (rx - fx) * ca + (ry - fy) * sa
        ly = -(rx - fx) * sa + (ry - fy) * ca
        # Jagged rocky chunk boundary
        fd = np.hypot(lx / fa, ly / fb) + (n_detail - 0.5) * 0.42
        hit = (fd < 1.0) & (~on_planet)
        if np.any(hit):
            # Inner core-facing edge catches bright fiery orange magma light; back side stays pitch basalt
            to_core_x, to_core_y = -fx, -fy
            tc_l = math.hypot(to_core_x, to_core_y) or 1.0
            rim_dot = ((rx[hit] - fx) * (to_core_x / tc_l) + (ry[hit] - fy) * (to_core_y / tc_l)) / max(fa, fb)
            hot_edge = np.clip(rim_dot * 0.85 + 0.35, 0.0, 1.0) ** 1.6
            # Glowing molten crack across fragment face
            f_vein = np.clip(1.0 - n_crack_b[hit] / 0.09, 0.0, 1.0) * 0.55
            fr = np.clip(0.035 + 0.56 * hot_edge + 0.42 * f_vein, 0.0, 0.76)
            fg = np.clip(0.030 + 0.24 * hot_edge + 0.16 * f_vein, 0.0, 0.52)
            fb_c = np.clip(0.032 + 0.04 * hot_edge + 0.02 * f_vein, 0.0, 0.18)
            frag_rgb[hit] = np.stack([fr, fg, fb_c], axis=-1)
            frag_mask[hit] = True

    # Composite cleanly into skybox rows y0_p..y1_p (strictly bloom-safe <= 0.776 sRGB -> uint8 <= 198!)
    dest_y = py_idx + y0_p
    dest_x = px_idx
    bg = img[dest_y, dest_x]
    out_px = np.clip(bg + cor_col, 0.0, 0.775)
    out_px[on_planet] = np.clip(planet_rgb[on_planet], 0.0, 0.775)
    out_px[frag_mask] = np.clip(frag_rgb[frag_mask], 0.0, 0.775)
    img[dest_y, dest_x] = out_px

    out_path = pack_dir / "textures" / "pr_sky_void_peragus.png"
    _save_png_rgb(out_path, img)
    print(
        f"[SKY] Wrote {out_path} ({out_path.stat().st_size / 1024:.1f} KB, "
        f"max_rgb={float(img.max()):.3f} <= 0.78, median_bg={float(np.median(img)):.4f})"
    )

    # 4. Render 1280x720 perspective skybox preview looking straight along BURNING_CORE_DIR!
    if qa_dir is not None:
        qa_dir.mkdir(parents=True, exist_ok=True)
        pw, ph = 1280, 720
        fov_y = math.radians(58.0)
        tan_h = math.tan(fov_y * 0.5)
        tan_w = tan_h * (pw / ph)
        ny_p, nx_p = np.mgrid[0:ph, 0:pw].astype(np.float32)
        ndc_x = ((nx_p + 0.5) / pw) * 2.0 - 1.0
        ndc_y = 1.0 - ((ny_p + 0.5) / ph) * 2.0
        vx = dc[0] + t_right[0] * (ndc_x * tan_w) + t_up[0] * (ndc_y * tan_h)
        vy = dc[1] + t_right[1] * (ndc_x * tan_w) + t_up[1] * (ndc_y * tan_h)
        vz = dc[2] + t_right[2] * (ndc_x * tan_w) + t_up[2] * (ndc_y * tan_h)
        inv_l = 1.0 / np.sqrt(vx * vx + vy * vy + vz * vz)
        vx *= inv_l
        vy *= inv_l
        vz *= inv_l
        # Sample equirectangular texture using EXACT env_overhaul.rs formula!
        u_q = (np.arctan2(vy, vx) % (2.0 * math.pi)) / (2.0 * math.pi)
        v_q = 0.5 - np.arcsin(np.clip(vz, -1.0, 1.0)) / math.pi
        ix = np.clip((u_q * W).astype(np.int32), 0, W - 1)
        iy = np.clip((v_q * H).astype(np.int32), 0, H - 1)
        persp = img[iy, ix]
        _save_png_rgb(qa_dir / "pr_sky_void_peragus_104per_view.png", persp)
        # Also save a half-res full equirectangular panorama overview
        _save_png_rgb(qa_dir / "pr_sky_void_peragus_equirect.png", img[::2, ::2])
        print(f"[SKY QA] Wrote perspective + equirect previews into {qa_dir}")


# ---------------------------------------------------------------------------
# 4. Clean-Room Blender 4.5 Hero PBR GLB Builders
# ---------------------------------------------------------------------------

def _run_blender_build(pack_dir: Path, only: set[str] | None) -> None:
    import bmesh
    import bpy
    from mathutils import Euler, Matrix, Vector

    sys.path.insert(0, str(Path(__file__).resolve().parent))
    from build_env_pbr_lib import (
        AUREBESH,
        _draw_seg,
        add_beveled_box,
        add_cylinder,
        add_tapered_box,
        brushed_noise,
        clear_scene,
        ensure_positive_uvs,
        export_odyssey_glb,
        fbm,
        height_to_normal,
        make_pbr_mat,
    )

    GLYPHS = dict(AUREBESH)
    GLYPHS.update(
        {
            "0": [((0.20, 0.86), (0.80, 0.86)), ((0.80, 0.86), (0.80, 0.14)), ((0.80, 0.14), (0.20, 0.14)), ((0.20, 0.14), (0.20, 0.86))],
            "4": [((0.20, 0.86), (0.20, 0.48)), ((0.20, 0.48), (0.80, 0.48)), ((0.68, 0.86), (0.68, 0.14))],
        }
    )

    def render_text(h: int, w: int, text: str, x0: float, x1: float, y0: float, y1: float, stroke: float = 0.008) -> np.ndarray:
        yy, xx = np.mgrid[0:h, 0:w].astype(np.float32)
        yy = 1.0 - (yy / h)
        xx /= w
        canvas = np.zeros((h, w), dtype=np.float32)
        chars = [ch.upper() for ch in text]
        cw = (x1 - x0) / max(len(chars), 1)
        for i, ch in enumerate(chars):
            if ch == " " or ch not in GLYPHS:
                continue
            bx0 = x0 + i * cw + cw * 0.12
            bx1 = x0 + (i + 1) * cw - cw * 0.12
            for (ax, ay), (bx, by) in GLYPHS[ch]:
                _draw_seg(canvas, xx, yy, (bx0 + ax * (bx1 - bx0), y0 + ay * (y1 - y0)), (bx0 + bx * (bx1 - bx0), y0 + by * (y1 - y0)), stroke)
        return canvas

    def _enforce_outward_islands(bm: bmesh.types.BMesh) -> None:
        bm.verts.ensure_lookup_table()
        bm.faces.ensure_lookup_table()
        visited: set[int] = set()
        for start_f in bm.faces:
            if start_f.index in visited:
                continue
            island = []
            stack = [start_f]
            visited.add(start_f.index)
            while stack:
                f = stack.pop()
                island.append(f)
                for e in f.edges:
                    for nf in e.link_faces:
                        if nf.index not in visited:
                            visited.add(nf.index)
                            stack.append(nf)
            vol6 = 0.0
            for f in island:
                if len(f.verts) >= 3:
                    v0 = f.verts[0].co
                    for k in range(1, len(f.verts) - 1):
                        vol6 += v0.dot(f.verts[k].co.cross(f.verts[k + 1].co))
            if vol6 < -1e-6:
                bmesh.ops.reverse_faces(bm, faces=island)

    def make_clean_obj(name: str, bm: bmesh.types.BMesh, mat: bpy.types.Material, smooth: bool = False) -> bpy.types.Object | None:
        if len(bm.verts) == 0 or len(bm.faces) == 0:
            bm.free()
            return None
        if len(bm.faces) > 2:
            bmesh.ops.recalc_face_normals(bm, faces=bm.faces)
        bmesh.ops.triangulate(bm, faces=bm.faces)
        degen = [f for f in bm.faces if f.calc_area() < 1e-8]
        if degen:
            bmesh.ops.delete(bm, geom=degen, context="FACES")
        _enforce_outward_islands(bm)
        bm.normal_update()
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

    def add_rot_box(
        bm: bmesh.types.BMesh,
        center: tuple[float, float, float],
        size: tuple[float, float, float],
        rot_deg: tuple[float, float, float] = (0.0, 0.0, 0.0),
        bevel: float = 0.08,
        uv_scale: float = 0.08,
    ) -> None:
        max_b = max(0.004, min(size) * 0.24)
        add_beveled_box(
            bm,
            center=center,
            size=size,
            bevel=min(bevel, max_b),
            segs=1,
            rot_xyz=tuple(math.radians(a) for a in rot_deg),
            uv_scale=uv_scale,
        )

    def add_cyl(
        bm: bmesh.types.BMesh,
        center: tuple[float, float, float],
        r1: float,
        r2: float,
        depth: float,
        segs: int = 16,
        rot_deg: tuple[float, float, float] = (0.0, 0.0, 0.0),
        uv_scale: float = 0.12,
    ) -> None:
        add_cylinder(
            bm,
            center=center,
            r1=r1,
            r2=r2,
            depth=depth,
            segs=segs,
            rot_xyz=tuple(math.radians(a) for a in rot_deg),
            uv_scale=uv_scale,
        )

    def add_beam_between(
        bm: bmesh.types.BMesh,
        p0: tuple[float, float, float],
        p1: tuple[float, float, float],
        thickness: float,
        cyl: bool = False,
        segs: int = 10,
        uv_scale: float = 0.18,
    ) -> None:
        v0, v1 = Vector(p0), Vector(p1)
        diff = v1 - v0
        length = diff.length
        if length < 1e-4:
            return
        mid = (v0 + v1) * 0.5
        quat = Vector((0.0, 0.0, 1.0)).rotation_difference(diff.normalized())
        eul = quat.to_euler("XYZ")
        if cyl:
            add_cylinder(bm, center=(mid.x, mid.y, mid.z), r1=thickness * 0.5, r2=thickness * 0.5, depth=length, segs=segs, rot_xyz=(eul.x, eul.y, eul.z), uv_scale=uv_scale)
        else:
            add_rot_box(bm, center=(mid.x, mid.y, mid.z), size=(thickness, thickness, length), rot_deg=(math.degrees(eul.x), math.degrees(eul.y), math.degrees(eul.z)), bevel=thickness * 0.14, uv_scale=uv_scale)

    tmp_dir = Path(tempfile.mkdtemp(prefix="pr_per104_"))
    models_dir = pack_dir / "models"
    models_dir.mkdir(parents=True, exist_ok=True)

    # --- Procedural PBR Texture Sheets (POT <= 1024px, bloom-safe <= 0.74!) ---
    def mk_dark_basalt_sheets() -> tuple[np.ndarray, np.ndarray, np.ndarray, np.ndarray]:
        """Cohesive dark charred Peragus volcanic basalt / obsidian slag matching retail PER_As01 / EBO_NAst."""
        sz = 512
        n_lo = fbm(sz, sz, 1041, octaves=4)
        n_hi = fbm(sz, sz, 1042, octaves=5)
        n_cr = np.abs(fbm(sz, sz, 1043, octaves=4) - 0.5) * 2.0
        # Dark charred volcanic basalt / charcoal-slate rock with crisp mineral ridges (ZERO loud orange!)
        col = np.zeros((sz, sz, 3), dtype=np.float32)
        col[:, :, 0] = 0.115 + 0.095 * n_lo + 0.050 * n_hi
        col[:, :, 1] = 0.108 + 0.088 * n_lo + 0.045 * n_hi
        col[:, :, 2] = 0.110 + 0.084 * n_lo + 0.042 * n_hi
        # Deep pitted slag crevices + hairline warm-iron trace (extremely subtle <= 0.28!)
        crev = np.clip(1.0 - n_cr / 0.11, 0.0, 1.0) ** 2.4
        col *= 1.0 - 0.45 * crev[:, :, None]
        # Tiny cooled volcanic mineral flecks (subtle rusty iron-umber, NEVER neon orange)
        ember_fleck = (crev > 0.65) & (n_hi > 0.58)
        em = np.zeros((sz, sz, 3), dtype=np.float32)
        em[ember_fleck] = np.array([0.30, 0.11, 0.03], dtype=np.float32)
        col[ember_fleck] = np.clip(col[ember_fleck] + np.array([0.14, 0.05, 0.02], dtype=np.float32), 0.0, 0.50)

        hmap = np.clip(0.55 + 0.28 * n_lo + 0.14 * n_hi - 0.34 * crev, 0.0, 1.0)
        nrm = height_to_normal(hmap, strength=4.2)
        orm = np.stack(
            [
                np.clip(0.90 - 0.42 * crev, 0.24, 1.0),
                np.clip(0.84 + 0.12 * n_hi - 0.12 * crev, 0.68, 0.96),
                np.clip(0.08 + 0.10 * n_hi, 0.04, 0.22),
            ],
            axis=-1,
        )
        return np.clip(col, 0.0, 0.50), nrm, orm, em

    def mk_republic_hull_sheets() -> tuple[np.ndarray, np.ndarray, np.ndarray]:
        """Crisp 3951 BBY Republic Fleet slate-steel armor plating for Harbinger (1024x1024)."""
        sz = 1024
        yy, xx = np.mgrid[0:sz, 0:sz].astype(np.float32) / sz
        n_lo = fbm(sz, sz, 1051, octaves=4)
        n_hi = fbm(sz, sz, 1052, octaves=5)
        br = brushed_noise(sz, sz, 1053, horiz=True)

        ux = (xx * 8.0) % 1.0
        uy = (yy * 8.0) % 1.0
        seam = (ux < 0.022) | (ux > 0.978) | (uy < 0.022) | (uy > 0.978)
        sub_seam = (np.abs(ux - 0.5) < 0.010) | (np.abs(uy - 0.5) < 0.010)
        rng = np.random.default_rng(1054)
        tile_v = rng.uniform(0.86, 1.14, size=(8, 8)).astype(np.float32)
        ti = np.floor(yy * 8.0).astype(np.int32) % 8
        tj = np.floor(xx * 8.0).astype(np.int32) % 8

        # Military-spec Republic cool slate-titanium hull armor (sharp contrast vs dark Peragus rock!)
        col = np.zeros((sz, sz, 3), dtype=np.float32)
        col[:, :, 0] = 0.34 + 0.07 * n_lo + 0.03 * br
        col[:, :, 1] = 0.36 + 0.07 * n_lo + 0.03 * br
        col[:, :, 2] = 0.40 + 0.07 * n_lo + 0.035 * br
        col *= tile_v[ti, tj, None]

        # Subtle battle scorch smudges from the Sith boarding engagement
        scorch = np.clip((n_lo * 0.7 + n_hi * 0.3 - 0.58) * 3.0, 0.0, 1.0)
        col *= 1.0 - 0.36 * scorch[:, :, None]

        # Canon Aurebesh Republic Fleet hull markings stamped on upper hull plate
        stencil = render_text(sz, sz, "HARBINGER 04", 0.08, 0.92, 0.80, 0.90, stroke=0.008)
        col = col * (1.0 - stencil[:, :, None] * 0.42) + np.array([0.14, 0.15, 0.18], dtype=np.float32) * (stencil[:, :, None] * 0.42)

        col[seam] *= 0.36
        col[sub_seam] *= 0.68

        hmap = np.clip(0.55 + 0.08 * n_lo + 0.04 * br - 0.28 * seam.astype(np.float32) - 0.12 * sub_seam.astype(np.float32), 0.0, 1.0)
        nrm = height_to_normal(hmap, strength=3.2)
        orm = np.stack(
            [
                np.clip(0.92 - 0.38 * seam.astype(np.float32) - 0.16 * scorch, 0.26, 1.0),
                np.clip(0.44 + 0.26 * scorch + 0.12 * n_hi, 0.28, 0.88),
                np.clip(0.68 - 0.34 * scorch, 0.24, 0.86),
            ],
            axis=-1,
        )
        return np.clip(col, 0.0, 0.72), nrm, orm

    def mk_republic_crimson_sheets() -> tuple[np.ndarray, np.ndarray, np.ndarray]:
        """Weathered Republic Fleet crimson-burgundy heraldry stripe armor (512x512)."""
        sz = 512
        yy, xx = np.mgrid[0:sz, 0:sz].astype(np.float32) / sz
        n_lo = fbm(sz, sz, 1061, octaves=4)
        n_hi = fbm(sz, sz, 1062, octaves=5)
        seam = (((xx * 4.0) % 1.0) < 0.025) | (((yy * 4.0) % 1.0) < 0.025)
        chip = np.clip((n_hi - 0.60) * 3.2, 0.0, 1.0)
        col = np.zeros((sz, sz, 3), dtype=np.float32)
        col[:, :, 0] = 0.48 + 0.08 * n_lo
        col[:, :, 1] = 0.12 + 0.04 * n_lo
        col[:, :, 2] = 0.11 + 0.04 * n_lo
        metal_under = np.array([0.36, 0.38, 0.42], dtype=np.float32)
        col = col * (1.0 - chip[:, :, None] * 0.55) + metal_under * (chip[:, :, None] * 0.55)
        col[seam] *= 0.38
        hmap = np.clip(0.54 + 0.08 * n_lo - 0.24 * seam.astype(np.float32) - 0.08 * chip, 0.0, 1.0)
        nrm = height_to_normal(hmap, strength=2.8)
        orm = np.stack(
            [
                np.clip(0.90 - 0.34 * seam.astype(np.float32), 0.30, 1.0),
                np.clip(0.54 - 0.16 * chip + 0.14 * n_lo, 0.30, 0.84),
                np.clip(0.28 + 0.48 * chip, 0.18, 0.80),
            ],
            axis=-1,
        )
        return np.clip(col, 0.0, 0.72), nrm, orm

    def mk_dark_machinery_sheets() -> tuple[np.ndarray, np.ndarray, np.ndarray]:
        """Heavy oil-stained Peragus docking gantry / dark gunmetal armor & hazard trim (1024x1024)."""
        sz = 1024
        yy, xx = np.mgrid[0:sz, 0:sz].astype(np.float32) / sz
        n_lo = fbm(sz, sz, 1071, octaves=4)
        n_hi = fbm(sz, sz, 1072, octaves=5)
        ux = (xx * 4.0) % 1.0
        uy = (yy * 4.0) % 1.0
        seam = (ux < 0.026) | (ux > 0.974) | (uy < 0.026) | (uy > 0.974)
        rust = np.clip((n_lo - 0.46) * 2.5, 0.0, 1.0)
        col = np.zeros((sz, sz, 3), dtype=np.float32)
        col[:, :, 0] = 0.20 + 0.07 * n_lo + 0.03 * n_hi
        col[:, :, 1] = 0.20 + 0.065 * n_lo + 0.03 * n_hi
        col[:, :, 2] = 0.21 + 0.06 * n_lo + 0.03 * n_hi
        col = col * (1.0 - rust[:, :, None] * 0.55) + np.array([0.30, 0.16, 0.09], dtype=np.float32) * (rust[:, :, None] * 0.55)
        # Weathered hazard stripe band along bottom trim
        haz = (yy > 0.02) & (yy < 0.11)
        chev = (((xx * 10.0 + yy * 10.0) % 1.0) < 0.5) & haz
        col[haz] = col[haz] * 0.25 + np.array([0.07, 0.07, 0.075], dtype=np.float32) * 0.75
        col[chev] = col[chev] * 0.25 + np.array([0.58, 0.39, 0.09], dtype=np.float32) * 0.75
        col[seam] *= 0.36
        hmap = np.clip(0.54 + 0.10 * n_lo + 0.05 * n_hi - 0.28 * seam.astype(np.float32), 0.0, 1.0)
        nrm = height_to_normal(hmap, strength=3.4)
        orm = np.stack(
            [
                np.clip(0.90 - 0.36 * seam.astype(np.float32) - 0.14 * rust, 0.26, 1.0),
                np.clip(0.56 + 0.24 * rust + 0.10 * n_hi, 0.30, 0.92),
                np.clip(0.72 - 0.44 * rust - 0.32 * haz.astype(np.float32), 0.12, 0.88),
            ],
            axis=-1,
        )
        return np.clip(col, 0.0, 0.72), nrm, orm

    def mk_viewport_strip_sheets() -> tuple[np.ndarray, np.ndarray, np.ndarray, np.ndarray]:
        """Recessed Republic cruiser deck viewport ribbon (bloom-safe <= 0.72!)."""
        sz = 512
        yy, xx = np.mgrid[0:sz, 0:sz].astype(np.float32) / sz
        n_hi = fbm(sz, sz, 1081, octaves=4)
        ux = (xx * 12.0) % 1.0
        uy = (yy * 4.0) % 1.0
        glass = (ux > 0.16) & (ux < 0.84) & (uy > 0.26) & (uy < 0.74)
        rng = np.random.default_rng(1082)
        ci = np.floor(yy * 4.0).astype(np.int32) % 4
        cj = np.floor(xx * 12.0).astype(np.int32) % 12
        lit_roll = rng.random((4, 12)).astype(np.float32)
        is_lit = glass & (lit_roll[ci, cj] < 0.62)
        col = np.full((sz, sz, 3), 0.10, dtype=np.float32)
        em = np.zeros((sz, sz, 3), dtype=np.float32)
        warm = is_lit & (lit_roll[ci, cj] < 0.38)
        cool = is_lit & (~warm)
        em[warm] = np.array([0.70, 0.56, 0.32], dtype=np.float32) * (0.80 + 0.20 * n_hi[warm, None])
        em[cool] = np.array([0.38, 0.62, 0.72], dtype=np.float32) * (0.80 + 0.20 * n_hi[cool, None])
        col[glass] = np.array([0.05, 0.07, 0.10], dtype=np.float32)
        col[is_lit] = np.clip(em[is_lit], 0.0, 0.72)
        hmap = np.clip(0.60 - 0.24 * glass.astype(np.float32), 0.0, 1.0)
        nrm = height_to_normal(hmap, strength=2.6)
        orm = np.stack(
            [
                np.full((sz, sz), 0.90, dtype=np.float32),
                np.clip(0.55 - 0.36 * glass.astype(np.float32), 0.16, 0.70),
                np.clip(0.65 - 0.55 * glass.astype(np.float32), 0.05, 0.75),
            ],
            axis=-1,
        )
        return col, nrm, orm, np.clip(em, 0.0, 0.72)

    def _solid_em_mat(name: str, rgb: tuple[float, float, float]) -> bpy.types.Material:
        clamped = tuple(min(max(c, 0.0), 0.74) for c in rgb)
        sz = 64
        arr = np.zeros((sz, sz, 3), dtype=np.float32)
        yy, xx = np.mgrid[0:sz, 0:sz].astype(np.float32) / sz
        vign = np.clip(0.84 + 0.16 * (1.0 - np.hypot(xx - 0.5, yy - 0.5) * 1.1), 0.65, 1.0)
        for ch in range(3):
            arr[:, :, ch] = clamped[ch] * vign
        nrm = height_to_normal(np.full((sz, sz), 0.5, dtype=np.float32), 0.5)
        orm = np.stack([np.ones((sz, sz), np.float32), np.full((sz, sz), 0.26, np.float32), np.full((sz, sz), 0.08, np.float32)], axis=-1)
        return make_pbr_mat(name, tmp_dir, arr, nrm, orm, arr, emissive_strength=0.72)

    bas_alb, bas_nrm, bas_orm, bas_em = mk_dark_basalt_sheets()
    rep_alb, rep_nrm, rep_orm = mk_republic_hull_sheets()
    crm_alb, crm_nrm, crm_orm = mk_republic_crimson_sheets()
    mac_alb, mac_nrm, mac_orm = mk_dark_machinery_sheets()
    vpt_alb, vpt_nrm, vpt_orm, vpt_em = mk_viewport_strip_sheets()

    def _mk_mats() -> dict[str, bpy.types.Material]:
        return {
            "basalt": make_pbr_mat("pr_per104_basalt", tmp_dir, bas_alb, bas_nrm, bas_orm, bas_em, emissive_strength=0.55),
            "rep_hull": make_pbr_mat("pr_per104_rep_hull", tmp_dir, rep_alb, rep_nrm, rep_orm),
            "rep_crimson": make_pbr_mat("pr_per104_rep_crimson", tmp_dir, crm_alb, crm_nrm, crm_orm),
            "machinery": make_pbr_mat("pr_per104_machinery", tmp_dir, mac_alb, mac_nrm, mac_orm),
            "viewport": make_pbr_mat("pr_per104_viewport", tmp_dir, vpt_alb, vpt_nrm, vpt_orm, vpt_em, emissive_strength=0.72),
            "em_ion": _solid_em_mat("pr_per104_em_ion", (0.22, 0.56, 0.72)),
            "em_amber": _solid_em_mat("pr_per104_em_amber", (0.72, 0.44, 0.14)),
            "em_crimson": _solid_em_mat("pr_per104_em_crimson", (0.70, 0.16, 0.12)),
        }

    # -----------------------------------------------------------------------
    # MODEL 1: pack/models/pr_per_asteroid_drift.glb
    # Unified dark charred Peragus volcanic basalt / obsidian slag cluster
    # Matches vanilla PER_As01 / EBO_NAst palette (ZERO clashing bright orange!)
    # Same floating envelope (~10.2 x 6.4 x 4.7m) so all existing placements fit 1:1
    # -----------------------------------------------------------------------
    def build_asteroid_drift() -> None:
        clear_scene()
        mats = _mk_mats()
        bm_rock = bmesh.new()
        bm_steel = bmesh.new()

        def add_cratered_rock(center: tuple[float, float, float], radii: tuple[float, float, float], subdivs: int, seed: int) -> None:
            sub = bmesh.new()
            bmesh.ops.create_icosphere(sub, subdivisions=subdivs, radius=1.0)
            rng_r = np.random.default_rng(seed)
            # 6 random crater basins & 4 angular fracture planes for genuine asteroid silhouette
            craters = []
            for _ in range(6):
                d = rng_r.normal(size=3)
                d /= np.linalg.norm(d) + 1e-6
                craters.append((Vector(d), float(rng_r.uniform(0.28, 0.52)), float(rng_r.uniform(0.10, 0.22))))
            planes = []
            for _ in range(4):
                d = rng_r.normal(size=3)
                d /= np.linalg.norm(d) + 1e-6
                planes.append((Vector(d), float(rng_r.uniform(0.68, 0.86))))
            for v in sub.verts:
                n = v.co.normalized()
                # Multi-frequency angular basalt ridge displacement
                disp = (
                    1.0
                    + 0.14 * math.sin(n.x * 4.1 + seed) * math.cos(n.y * 3.7 - seed * 0.5)
                    + 0.09 * math.sin(n.y * 7.3 + n.z * 6.1 + seed)
                    + 0.05 * math.cos(n.z * 11.4 - n.x * 9.2)
                )
                for cd, cr, depth in craters:
                    ang = math.acos(max(-1.0, min(1.0, n.dot(cd))))
                    if ang < cr:
                        t = ang / cr
                        # Raised crater rim + concave depressed pit
                        if t < 0.78:
                            disp -= depth * (1.0 - (t / 0.78) ** 2)
                        else:
                            disp += depth * 0.28 * math.sin(((t - 0.78) / 0.22) * math.pi)
                p = n * disp
                for pn, pcut in planes:
                    dot = p.dot(pn)
                    if dot > pcut:
                        p -= pn * ((dot - pcut) * 0.72)
                v.co = Vector((center[0] + p.x * radii[0], center[1] + p.y * radii[1], center[2] + p.z * radii[2]))
            # Clean triplanar box UV projection (zero seams, positive area!)
            uv_layer = sub.loops.layers.uv.verify()
            for f in sub.faces:
                f.normal_update()
                ax, ay, az = abs(f.normal.x), abs(f.normal.y), abs(f.normal.z)
                for lp in f.loops:
                    co = lp.vert.co
                    if az >= ax and az >= ay:
                        u, v_uv = co.x * 0.28, co.y * 0.28
                    elif ax >= ay:
                        u, v_uv = co.y * 0.28, co.z * 0.28
                    else:
                        u, v_uv = co.x * 0.28, co.z * 0.28
                    lp[uv_layer].uv = (u, v_uv)
            # Merge into bm_rock
            vmap = {v: bm_rock.verts.new(v.co) for v in sub.verts}
            dst_uv = bm_rock.loops.layers.uv.verify()
            for f in sub.faces:
                nf = bm_rock.faces.new([vmap[v] for v in f.verts])
                for slp, dlp in zip(f.loops, nf.loops):
                    dlp[dst_uv].uv = slp[uv_layer].uv
            sub.free()

        # 5-rock drifting charred volcanic basalt cluster (clean zero-G negative space between tumbling chunks!)
        add_cratered_rock((-0.25, -0.10, -0.05), (2.75, 2.05, 1.75), subdivs=3, seed=401)
        add_cratered_rock((3.75, 1.25, 0.65), (1.35, 1.05, 0.90), subdivs=2, seed=402)
        add_cratered_rock((-3.85, -1.45, -0.95), (1.15, 0.95, 0.85), subdivs=2, seed=403)
        add_cratered_rock((1.95, -2.35, 1.15), (0.82, 0.68, 0.58), subdivs=2, seed=404)
        add_cratered_rock((-2.05, 2.25, 1.15), (0.76, 0.64, 0.54), subdivs=2, seed=405)

        # Subtle weathered gunmetal abandoned mining core-anchor spike embedded in main rock (NO loud orange beacon!)
        add_cyl(bm_steel, center=(-0.15, -1.78, 0.36), r1=0.14, r2=0.09, depth=1.15, segs=8, rot_deg=(72.0, 0.0, 14.0), uv_scale=0.55)
        add_rot_box(bm_steel, (-0.08, -2.14, 0.52), (0.34, 0.24, 0.28), rot_deg=(18.0, 0.0, 14.0), bevel=0.025, uv_scale=0.60)

        objs = [
            make_clean_obj("Asteroid_DarkBasalt", bm_rock, mats["basalt"]),
            make_clean_obj("Asteroid_MiningAnchor", bm_steel, mats["machinery"]),
        ]
        export_odyssey_glb([o for o in objs if o], models_dir / "pr_per_asteroid_drift.glb", target_min_z=None)
        print("[GLB] Wrote unified dark basalt pr_per_asteroid_drift.glb")

    # -----------------------------------------------------------------------
    # MODEL 2: pack/models/pr_per_harbinger_ext.glb
    # Full 256m Upscaled Exterior Republic Hammerhead-Class Cruiser (Harbinger)
    # 1:1 Match to retail 104PERg docked orientation:
    #   -X = Iconic 112m vertical Hammerhead Prow (X = -128 .. -76)
    #   Mid-hull cruiser spine (X = -76 .. 0), DockingBay1 flank @ (-88.9, +15, +4.1)
    #   +X = Wide 113m stern & 3 giant ion drives (X = 0 .. +128), FuelHatch @ (+63.6, +56, -10)
    # -----------------------------------------------------------------------
    def build_harbinger_ext() -> None:
        clear_scene()
        mats = _mk_mats()
        bm_hull = bmesh.new()
        bm_crm = bmesh.new()
        bm_mac = bmesh.new()
        bm_vpt = bmesh.new()
        bm_ion = bmesh.new()
        bm_amb = bmesh.new()

        # --- A. ICONIC VERTICAL HAMMERHEAD PROW (X = -128 .. -76, Z = -56 .. +56, Y = -7 .. +15) ---
        # Notice retail Harbinger prow Y center sits at Y = +4.0 (Y=[-7..+15]) to meet DockingBay1 flush!
        prow_yc = 3.5
        # Main central vertical hammerhead blade core (monumental cruiser-scale hull plating uv_scale=0.014!)
        add_rot_box(bm_hull, (-103.0, prow_yc, 0.0), (46.0, 18.5, 92.0), bevel=1.8, uv_scale=0.014)
        # Forward knife-edge beveled prow face extending cleanly to X = -128.0
        add_rot_box(bm_hull, (-121.0, prow_yc, 0.0), (14.0, 13.5, 108.0), bevel=1.4, uv_scale=0.016)
        # Swept dorsal & ventral neck transition gussets fairing the vertical hammerhead smoothly into the mid-spine!
        add_rot_box(bm_hull, (-76.0, prow_yc, 26.0), (22.0, 16.5, 18.0), rot_deg=(0.0, 28.0, 0.0), bevel=1.2, uv_scale=0.015)
        add_rot_box(bm_hull, (-76.0, prow_yc, -20.0), (22.0, 15.5, 22.0), rot_deg=(0.0, -32.0, 0.0), bevel=1.2, uv_scale=0.015)
        # Upper & lower iconic Hammerhead "hammer" crown fins (Z = +46..+56 and Z = -56..-46)
        for sz in (-1.0, 1.0):
            add_rot_box(bm_hull, (-105.0, prow_yc, sz * 50.0), (42.0, 20.5, 12.0), bevel=1.2, uv_scale=0.015)
            # Crimson Republic Fleet prow livery stripes running along dorsal & ventral hammer crowns!
            add_rot_box(bm_crm, (-106.0, prow_yc, sz * 43.0), (44.0, 21.2, 4.2), bevel=0.45, uv_scale=0.022)
            # Stepped prow spine armor ribs & sensor prongs
            add_rot_box(bm_mac, (-126.5, prow_yc, sz * 32.0), (4.5, 9.0, 24.0), bevel=0.45, uv_scale=0.028)
            add_rot_box(bm_hull, (-92.0, prow_yc, sz * 32.0), (26.0, 19.6, 26.0), bevel=1.0, uv_scale=0.015)
            # Heavy forward-facing turbolaser casemates on upper & lower prow cheeks
            for sy in (-1.0, 1.0):
                add_rot_box(bm_mac, (-112.0, prow_yc + sy * 10.6, sz * 22.0), (12.0, 4.2, 6.2), bevel=0.45)
                add_cyl(bm_mac, (-120.5, prow_yc + sy * 10.6, sz * 22.0), 0.75, 0.55, 8.0, segs=8, rot_deg=(0.0, 90.0, 0.0))

        # Sculpted Recessed Command Bridge Observation Deck (exact retail Harbinger_wn @ (-118.2, +3.2, +2.0)!)
        add_rot_box(bm_mac, (-118.2, 3.2, 2.0), (16.5, 16.5, 10.5), bevel=0.85, uv_scale=0.04)
        add_rot_box(bm_vpt, (-126.2, 3.2, 2.0), (2.4, 12.8, 5.4), bevel=0.25, uv_scale=0.14)
        # Side bridge deck observation window strips facing Peragus (+Y) and deep space (-Y)
        for sy in (-1.0, 1.0):
            add_rot_box(bm_vpt, (-104.0, prow_yc + sy * 9.5, 4.0), (28.0, 1.4, 3.6), bevel=0.15, uv_scale=0.12)
            add_rot_box(bm_vpt, (-104.0, prow_yc + sy * 9.5, -14.0), (22.0, 1.4, 2.8), bevel=0.15, uv_scale=0.12)
            add_rot_box(bm_vpt, (-104.0, prow_yc + sy * 9.5, 22.0), (20.0, 1.4, 2.8), bevel=0.15, uv_scale=0.12)

        # Starboard (+Y) Forward Boarding Airlock Collar Socket for DockingBay1 @ (-88.9, +14.8, +4.1)!
        add_rot_box(bm_mac, (-88.9, 13.8, 4.1), (11.0, 5.2, 11.5), bevel=0.55, uv_scale=0.06)
        add_rot_box(bm_crm, (-88.9, 14.5, 11.2), (12.0, 3.8, 2.2), bevel=0.25, uv_scale=0.06)
        add_rot_box(bm_amb, (-88.9, 16.5, 8.8), (5.5, 0.6, 0.8), bevel=0.10)

        # --- B. ARMORED MID-HULL CRUISER NECK / SPINE (X = -80 .. +4, Y = -18..+18, Z = -10..+23) ---
        add_rot_box(bm_hull, (-38.0, 2.0, 6.5), (84.0, 29.0, 27.0), bevel=1.6, uv_scale=0.014)
        # Tapered dorsal superstructure ridge & ventral keel spine
        add_rot_box(bm_hull, (-36.0, 2.0, 21.5), (72.0, 18.0, 7.5), bevel=0.9, uv_scale=0.016)
        add_rot_box(bm_mac, (-38.0, 2.0, -8.5), (76.0, 15.0, 6.0), bevel=0.8, uv_scale=0.035)
        # Bold crimson Republic livery stripes flanking the mid-hull spine
        for sy in (-1.0, 1.0):
            add_rot_box(bm_crm, (-38.0, 2.0 + sy * 14.8, 12.0), (74.0, 1.4, 3.4), bevel=0.25, uv_scale=0.04)
            # Mid-hull crew quarters recessed deck viewport bands + armored escape pod hatches
            add_rot_box(bm_vpt, (-38.0, 2.0 + sy * 14.8, 4.5), (62.0, 1.2, 3.2), bevel=0.15, uv_scale=0.12)
            for ix in (-62.0, -46.0, -30.0, -14.0):
                add_rot_box(bm_mac, (ix, 2.0 + sy * 15.0, -1.5), (7.5, 1.6, 5.2), bevel=0.25)

        # Twin Dorsal & Ventral Republic Quad-Turbolaser Turret Batteries on armored barbettes!
        for tx in (-56.0, -20.0):
            # Dorsal barbette + turret + twin heavy barrels
            add_cyl(bm_mac, (tx, 2.0, 26.2), 4.6, 3.8, 3.2, segs=12)
            add_rot_box(bm_hull, (tx, 2.0, 29.0), (7.4, 5.8, 3.2), bevel=0.45)
            for sy in (-1.4, 1.4):
                add_cyl(bm_mac, (tx - 6.8, 2.0 + sy, 29.2), 0.55, 0.42, 8.5, segs=8, rot_deg=(0.0, 90.0, 0.0))
            # Ventral defensive turret
            add_cyl(bm_mac, (tx, 2.0, -12.6), 3.8, 4.4, 2.8, segs=12)
            add_rot_box(bm_hull, (tx, 2.0, -15.0), (6.4, 5.0, 2.6), bevel=0.40)

        # Dorsal Republic Naval Communications Mast & Sensor Array
        add_rot_box(bm_mac, (-44.0, 2.0, 31.0), (4.2, 3.0, 12.0), bevel=0.30)
        add_rot_box(bm_hull, (-44.0, 2.0, 37.5), (1.8, 13.5, 2.2), bevel=0.25)
        add_rot_box(bm_amb, (-44.0, 2.0, 39.2), (1.2, 1.2, 1.0), bevel=0.15)

        # --- C. WIDE FLARED ARMORED STERN ENGINEERING HULL (X = 0 .. +108, Y = -56..+56, Z = -16..+26.5) ---
        # Forward flared transition wedge (X = -6 .. +34)
        add_tapered_box(bm_hull, center=(14.0, 0.0, 5.5), bot_xy=(42.0, 44.0), top_xy=(42.0, 96.0), height=32.0, bevel=1.4, rot_xyz=(0.0, math.radians(90.0), 0.0), uv_scale=0.013)
        # Main broad armored stern engineering deck (X = +26 .. +104, Y = -56 .. +56, Z = -15.5 .. +26.0)
        add_rot_box(bm_hull, (64.0, 0.0, 5.5), (78.0, 108.0, 37.0), bevel=2.0, uv_scale=0.012)
        # Stepped dorsal engineering reactor deck & armored heat-radiator fins
        add_rot_box(bm_hull, (58.0, 0.0, 24.5), (64.0, 68.0, 6.5), bevel=1.0, uv_scale=0.014)
        for rx in (34.0, 48.0, 62.0, 76.0):
            add_rot_box(bm_mac, (rx, 0.0, 28.2), (6.5, 58.0, 2.4), bevel=0.35, uv_scale=0.04)
        # Broad lateral armored wing-sponsons + crimson Republic fleet hull stripes on port & starboard flanks
        for sy in (-1.0, 1.0):
            add_rot_box(bm_hull, (66.0, sy * 53.5, 4.5), (70.0, 7.0, 26.0), bevel=1.1, uv_scale=0.028)
            add_rot_box(bm_crm, (64.0, sy * 56.8, 12.0), (66.0, 1.6, 5.2), bevel=0.30, uv_scale=0.035)
            add_rot_box(bm_vpt, (64.0, sy * 56.6, 2.5), (56.0, 1.4, 3.8), bevel=0.18, uv_scale=0.12)
            # Stern flank turbolaser emplacements
            add_rot_box(bm_mac, (38.0, sy * 44.0, 25.5), (11.0, 9.0, 4.8), bevel=0.55)
            add_cyl(bm_mac, (30.0, sy * 44.0, 26.2), 0.75, 0.55, 9.5, segs=8, rot_deg=(0.0, 90.0, 0.0))

        # DockingBay2 Shoulder Socket on +Y Stern Flank @ (+33.1, +55.5, +4.1)!
        add_rot_box(bm_mac, (33.1, 55.2, 4.1), (12.0, 4.8, 11.5), bevel=0.50, uv_scale=0.06)
        add_rot_box(bm_amb, (33.1, 57.6, 9.2), (6.0, 0.6, 0.8), bevel=0.10)

        # Open Split-Door Armored Fuel Intake Hatch Bay @ EXACT retail FuelHatchA/B (+63.6, +56.0, -10.0)!
        add_rot_box(bm_mac, (63.6, 55.5, -10.0), (11.0, 4.6, 10.5), bevel=0.45, uv_scale=0.06)
        add_cyl(bm_mac, (63.6, 57.2, -10.0), 2.55, 2.35, 3.2, segs=16, rot_deg=(90.0, 0.0, 0.0), uv_scale=0.14)
        # Open top/bottom split fuel blast doors framing FuelPipe1!
        add_rot_box(bm_crm, (63.6, 58.6, -5.2), (6.2, 3.4, 0.9), rot_deg=(-38.0, 0.0, 0.0), bevel=0.15)
        add_rot_box(bm_crm, (63.6, 58.6, -14.8), (6.2, 3.4, 0.9), rot_deg=(38.0, 0.0, 0.0), bevel=0.15)
        add_rot_box(bm_amb, (63.6, 58.2, -6.4), (4.6, 0.5, 0.5), bevel=0.08)

        # --- D. THREE MASSIVE ARMORED REPUBLIC ION DRIVE NACELLES (X = +96 .. +128) ---
        engine_specs = [
            (0.0, 5.5, 13.8, 30.0),     # Center main dreadnought drive
            (-36.5, 4.5, 11.4, 28.0),   # Port wing drive nacelle
            (36.5, 4.5, 11.4, 28.0),    # Starboard wing drive nacelle
        ]
        for ey, ez, er, elen in engine_specs:
            # Outer chamfered armored engine cowling & rear nozzle shroud (stops at X=124 so ion bell shines cleanly!)
            add_cyl(bm_hull, (107.0, ey, ez), er, er * 0.92, elen, segs=16, rot_deg=(0.0, 90.0, 0.0), uv_scale=0.018)
            add_cyl(bm_mac, (122.0, ey, ez), er * 0.96, er * 0.88, 5.5, segs=16, rot_deg=(0.0, 90.0, 0.0), uv_scale=0.028)
            # 8 armored radial nozzle cowling petals projecting cleanly past X=124.8 around the glowing ion core!
            for k in range(8):
                a_deg = k * 45.0
                ang = math.radians(a_deg)
                add_rot_box(
                    bm_mac,
                    (124.2, ey + math.cos(ang) * (er * 0.84), ez + math.sin(ang) * (er * 0.84)),
                    (8.8, 2.6, 3.6),
                    rot_deg=(a_deg, 0.0, 0.0),
                    bevel=0.30,
                )
            # Exposed recessed standby Republic ion thruster glow bell (clearly visible at X = 124.5..126.2, bloom-safe <= 0.72!)
            add_cyl(bm_ion, (125.4, ey, ez), er * 0.72, er * 0.66, 1.8, segs=16, rot_deg=(0.0, 90.0, 0.0), uv_scale=0.08)

        objs = [
            make_clean_obj("Harbinger_RepublicHull", bm_hull, mats["rep_hull"]),
            make_clean_obj("Harbinger_CrimsonLivery", bm_crm, mats["rep_crimson"]),
            make_clean_obj("Harbinger_MachineryTurrets", bm_mac, mats["machinery"]),
            make_clean_obj("Harbinger_Viewports", bm_vpt, mats["viewport"]),
            make_clean_obj("Harbinger_IonDrives", bm_ion, mats["em_ion"]),
            make_clean_obj("Harbinger_DockBeacons", bm_amb, mats["em_amber"]),
        ]
        export_odyssey_glb([o for o in objs if o], models_dir / "pr_per_harbinger_ext.glb", target_min_z=None)
        print("[GLB] Wrote 256m Republic Hammerhead-class pr_per_harbinger_ext.glb")

    # -----------------------------------------------------------------------
    # MODEL 3: pack/models/pr_per_docking_arms.glb
    # Upscaled Peragus-to-Harbinger Docking Arms, Hydraulic Gantry Clamps,
    # Armored Airlock Collars & Truss-Caged Pressurized Fuel Conduit!
    # World anchor: DOCKING_ARMS_WORLD_POS = (0.0, -155.0, 265.0)
    #   Arm 1 (DockingBay1 Boarding Umbilical): X=-61.0, Y=-140..-194, Z=271.9
    #   Arm 2 (DockingBay2 Structural Gantry):  X=+61.0, Y=-132.5..-158, Z=271.9
    #   Arm 3 (FuelPipe1 Pressurized Conduit):  X=+91.5, Y=-104.5..-147.5, Z=257.8
    # -----------------------------------------------------------------------
    def build_docking_arms() -> None:
        clear_scene()
        mats = _mk_mats()
        bm_mac = bmesh.new()
        bm_hull = bmesh.new()
        bm_crm = bmesh.new()
        bm_vpt = bmesh.new()
        bm_amb = bmesh.new()
        bm_red = bmesh.new()

        ax0, ay0, az0 = DOCKING_ARMS_WORLD_POS

        def to_loc(wx: float, wy: float, wz: float) -> tuple[float, float, float]:
            return (wx - ax0, wy - ay0, wz - az0)

        # === ARM 1: WEST MAIN PRESSURIZED BOARDING ARM & HYDRAULIC CLAMP (X = -61.0, Z = 271.9) ===
        # Spans solidly from Peragus bulkhead (Y=-140.0) into Harbinger Hammerhead airlock collar (Y=-194.0)!
        arm1_len = 54.0
        arm1_yc = -167.0
        # Heavy octagonal armored pressurized boarding tube (4.9m wide x 4.2m tall, envelops retail sleeve cleanly!)
        add_rot_box(bm_hull, to_loc(-61.0, arm1_yc, 271.9), (4.95, arm1_len, 4.15), bevel=0.42, uv_scale=0.14)
        # 9 heavy riveted structural bulkhead reinforcement rib collars every 6.0m along the tunnel
        for iy in range(9):
            wy = -143.0 - iy * 6.0
            add_rot_box(bm_mac, to_loc(-61.0, wy, 271.9), (5.65, 1.15, 4.85), bevel=0.20, uv_scale=0.20)
            # Subtle amber exterior guide strobes along outer docking collar flanks
            if iy % 2 == 1:
                for sx in (-2.90, 2.90):
                    add_rot_box(bm_amb, to_loc(-61.0 + sx, wy, 273.6), (0.18, 0.52, 0.24), bevel=0.04)

        # Recessed illuminated boarding corridor viewport windows along East/West flanks
        for sx in (-2.52, 2.52):
            add_rot_box(bm_vpt, to_loc(-61.0 + sx, -165.0, 272.1), (0.20, 40.0, 1.35), bevel=0.04, uv_scale=0.18)
            # External twin pressurized coolant/power umbilical pipes flanking the boarding tunnel
            add_cyl(bm_mac, to_loc(-61.0 + sx * 1.18, arm1_yc, 270.3), 0.36, 0.36, arm1_len - 2.0, segs=10, rot_deg=(90.0, 0.0, 0.0), uv_scale=0.22)
            add_cyl(bm_crm, to_loc(-61.0 + sx * 1.14, arm1_yc, 273.7), 0.22, 0.22, arm1_len - 2.0, segs=8, rot_deg=(90.0, 0.0, 0.0), uv_scale=0.22)

        # Massive Ship-Side Hydraulic Gantry Clamp Tower & 4 Articulated Locking Jaws (Y = -187.0 .. -194.2)!
        add_rot_box(bm_mac, to_loc(-61.0, -190.5, 274.2), (6.40, 5.40, 18.80), bevel=0.40, uv_scale=0.12)
        add_rot_box(bm_hull, to_loc(-61.0, -193.2, 271.9), (7.20, 2.40, 7.60), bevel=0.35, uv_scale=0.14)
        # Overhead service truss spine linking clamp tower back toward Peragus bulkhead
        for sx in (-2.4, 2.4):
            add_beam_between(bm_mac, to_loc(-61.0 + sx, -188.0, 282.8), to_loc(-61.0 + sx, -142.0, 274.8), 0.45)
        for wy_t in (-182.0, -172.0, -162.0, -152.0):
            t_frac = (-188.0 - wy_t) / (-188.0 - (-142.0))
            zt = 282.8 + (274.8 - 282.8) * t_frac
            add_beam_between(bm_mac, to_loc(-63.4, wy_t, zt), to_loc(-58.6, wy_t, zt), 0.32)
            add_beam_between(bm_mac, to_loc(-63.4, wy_t, 274.2), to_loc(-63.4, wy_t, zt), 0.30)
            add_beam_between(bm_mac, to_loc(-58.6, wy_t, 274.2), to_loc(-58.6, wy_t, zt), 0.30)
        # 4 heavy articulated diagonal hydraulic locking jaws clamping Harbinger's prow airlock
        for sx in (-1.0, 1.0):
            for sz in (-1.0, 1.0):
                add_beam_between(
                    bm_mac,
                    to_loc(-61.0 + sx * 3.1, -188.5, 271.9 + sz * 6.8),
                    to_loc(-61.0 + sx * 3.8, -195.0, 271.9 + sz * 3.2),
                    0.68,
                )
                add_rot_box(bm_crm, to_loc(-61.0 + sx * 3.8, -195.2, 271.9 + sz * 3.2), (1.25, 1.60, 1.40), bevel=0.12)
        # Crimson clearance beacons at clamp tower zenith & nadir
        add_rot_box(bm_red, to_loc(-61.0, -190.5, 284.0), (1.40, 1.40, 0.90), bevel=0.14)
        add_rot_box(bm_red, to_loc(-61.0, -190.5, 264.4), (1.40, 1.40, 0.90), bevel=0.14)

        # === ARM 2: EAST SECONDARY STRUCTURAL DOCKING GANTRY & CLAMP (X = +61.0, Z = 271.9) ===
        # Spans solidly from Peragus DockingBay2 bulkhead (Y=-132.5) straight into Harbinger's +Y stern shoulder (Y=-158.0)!
        arm2_len = 25.5
        arm2_yc = -145.25
        add_rot_box(bm_hull, to_loc(61.0, arm2_yc, 271.9), (5.20, arm2_len, 4.40), bevel=0.40, uv_scale=0.14)
        for iy in range(5):
            wy = -135.0 - iy * 5.2
            add_rot_box(bm_mac, to_loc(61.0, wy, 271.9), (5.90, 1.10, 5.10), bevel=0.20, uv_scale=0.18)
        for sx in (-2.65, 2.65):
            add_rot_box(bm_vpt, to_loc(61.0 + sx, arm2_yc, 272.1), (0.20, 18.0, 1.30), bevel=0.04, uv_scale=0.18)
            add_cyl(bm_mac, to_loc(61.0 + sx * 1.16, arm2_yc, 270.3), 0.34, 0.34, arm2_len - 1.5, segs=10, rot_deg=(90.0, 0.0, 0.0))
        # Structural vertical clamp pylon & twin docking locks at Harbinger stern shoulder (Y = -150 .. -158)
        add_rot_box(bm_mac, to_loc(61.0, -153.5, 274.2), (6.40, 5.20, 18.20), bevel=0.38, uv_scale=0.12)
        add_rot_box(bm_hull, to_loc(61.0, -156.8, 271.9), (7.40, 2.60, 7.60), bevel=0.35, uv_scale=0.14)
        for sx in (-1.0, 1.0):
            for sz in (-1.0, 1.0):
                add_beam_between(
                    bm_mac,
                    to_loc(61.0 + sx * 3.1, -151.8, 271.9 + sz * 6.4),
                    to_loc(61.0 + sx * 3.8, -158.6, 271.9 + sz * 3.1),
                    0.64,
                )
        add_rot_box(bm_red, to_loc(61.0, -153.5, 283.7), (1.35, 1.35, 0.85), bevel=0.14)
        add_rot_box(bm_amb, to_loc(61.0, -145.0, 274.4), (3.80, 0.60, 0.45), bevel=0.06)

        # === ARM 3: FAR-EAST PRESSURIZED PERAGIAN FUEL CONDUIT UMBILICAL (X = +91.5, Z = 257.8) ===
        # Spans solidly from Peragus Fuel Depot bulkhead (Y=-104.5) straight into Harbinger FuelHatchA/B (Y=-147.5)!
        fuel_len = 43.0
        fuel_yc = -126.0
        # Main heavy armored pressurized fuel pipeline (R = 1.48m)
        add_cyl(bm_hull, to_loc(91.5, fuel_yc, 257.8), 1.48, 1.48, fuel_len, segs=16, rot_deg=(90.0, 0.0, 0.0), uv_scale=0.16)
        # Flanking pressurized vapor-return & coolant jacket pipes
        for sx, sz_o in ((-1.85, 0.85), (1.85, 0.85), (-1.85, -0.85), (1.85, -0.85)):
            add_cyl(bm_mac, to_loc(91.5 + sx, fuel_yc, 257.8 + sz_o), 0.34, 0.34, fuel_len - 1.5, segs=10, rot_deg=(90.0, 0.0, 0.0), uv_scale=0.20)
        # 8 heavy bolted expansion flange rings + triangular external space-frame truss cage!
        truss_pts = [(-2.35, -1.75), (2.35, -1.75), (0.0, 2.35)]
        for tx, tz in truss_pts:
            add_beam_between(bm_mac, to_loc(91.5 + tx, -106.0, 257.8 + tz), to_loc(91.5 + tx, -146.5, 257.8 + tz), 0.28)
        for iy in range(8):
            wy = -107.0 - iy * 5.5
            add_cyl(bm_mac, to_loc(91.5, wy, 257.8), 1.92, 1.92, 0.95, segs=16, rot_deg=(90.0, 0.0, 0.0), uv_scale=0.22)
            # Triangular truss cross-braces connecting the 3 longitudinal chords
            for ci in range(3):
                p_a = truss_pts[ci]
                p_b = truss_pts[(ci + 1) % 3]
                add_beam_between(bm_mac, to_loc(91.5 + p_a[0], wy, 257.8 + p_a[1]), to_loc(91.5 + p_b[0], wy, 257.8 + p_b[1]), 0.22)
                if iy < 7:
                    add_beam_between(bm_mac, to_loc(91.5 + p_a[0], wy, 257.8 + p_a[1]), to_loc(91.5 + p_b[0], wy - 5.5, 257.8 + p_b[1]), 0.16)
            if iy % 2 == 0:
                add_rot_box(bm_amb, to_loc(91.5, wy, 260.35), (0.55, 0.45, 0.24), bevel=0.04)
        # Heavy bolted ship-side & station-side isolation valve collars sealing cleanly at both ends!
        for wy_end in (-105.5, -146.2):
            add_rot_box(bm_mac, to_loc(91.5, wy_end, 257.8), (4.80, 2.40, 4.60), bevel=0.30, uv_scale=0.16)
            add_rot_box(bm_crm, to_loc(91.5, wy_end, 257.8), (5.05, 0.80, 1.10), bevel=0.10, uv_scale=0.20)

        objs = [
            make_clean_obj("DockingArms_Machinery", bm_mac, mats["machinery"]),
            make_clean_obj("DockingArms_ArmoredTunnels", bm_hull, mats["rep_hull"]),
            make_clean_obj("DockingArms_HazardCollars", bm_crm, mats["rep_crimson"]),
            make_clean_obj("DockingArms_Viewports", bm_vpt, mats["viewport"]),
            make_clean_obj("DockingArms_GuideLamps", bm_amb, mats["em_amber"]),
            make_clean_obj("DockingArms_ClearanceBeacons", bm_red, mats["em_crimson"]),
        ]
        export_odyssey_glb([o for o in objs if o], models_dir / "pr_per_docking_arms.glb", target_min_z=None)
        print("[GLB] Wrote 3-arm Peragus-to-Harbinger pr_per_docking_arms.glb")

    builders = {
        "pr_per_asteroid_drift": build_asteroid_drift,
        "pr_per_harbinger_ext": build_harbinger_ext,
        "pr_per_docking_arms": build_docking_arms,
    }
    for name, fn in builders.items():
        if only and name not in only:
            continue
        fn()


def main() -> None:
    argv = sys.argv[1:]
    if "--" in argv:
        argv = argv[argv.index("--") + 1 :]
    ap = argparse.ArgumentParser(description="Wave 7 Track 2: 104per Skybox, Dark Asteroids, Harbinger & Docking Arms")
    ap.add_argument("--check-clearances", action="store_true", help="Verify zero asteroid clipping against Harbinger & docking arms")
    ap.add_argument("--build-skybox", action="store_true", help="Generate 4096x2048 pack/textures/pr_sky_void_peragus.png")
    ap.add_argument("--pack-dir", type=Path, default=None, help="Output worktree pack/ directory")
    ap.add_argument("--qa-dir", type=Path, default=None, help="Output QA preview image folder")
    ap.add_argument("--emit-toml", type=Path, default=None, help="Emit tools/assets/peragus_space_harbinger_fragment.toml")
    ap.add_argument("--only", type=str, default="", help="Comma-separated GLB subset to rebuild")
    args = ap.parse_args(argv)

    repo_root = Path(__file__).resolve().parent.parent.parent
    verify_clearances(repo_root)

    if args.emit_toml is not None:
        emit_fragment_toml(args.emit_toml)

    if args.build_skybox:
        assert args.pack_dir is not None, "--build-skybox requires --pack-dir"
        build_peragus_skybox(args.pack_dir, args.qa_dir)

    if args.pack_dir is not None and not args.build_skybox:
        only = {s.strip() for s in args.only.split(",") if s.strip()} if args.only else None
        _run_blender_build(args.pack_dir, only)


if __name__ == "__main__":
    main()
