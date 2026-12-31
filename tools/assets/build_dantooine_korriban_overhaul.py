#!/usr/bin/env python3
r"""
Project Redemption -- Wave 5B: Dantooine (601dan/605dan/650dan) & Korriban (701kor/702kor)
Clean-Room 3951 BBY Old Republic Hero PBR Asset Builder (Blender 4.5 CPU -t 4 + NumPy).

Generates 6 weathered 3951 BBY Dantooine pastoral/Enclave & Korriban Sith hero GLBs
strictly inside the active worktree `pack/models/` directory (`odyssey_z_up = true`,
bloom-safe emissives <= 0.72, 0.0% inverted UVs, 0 degenerate tris, 0 red backfaces,
canon Aurebesh ONLY -- zero English text):

  1. pr_dan_enclave_colonnade.glb -- Blast-scarred fluted ivory-marble Jedi Enclave arch/column
  2. pr_dan_khoonda_relay.glb     -- Weathered Khoonda Militia perimeter sensor tower (Aurebesh KHOONDA)
  3. pr_dan_field_shrine.glb      -- Overgrown pastoral Dantooine stone boundary marker + MASK ferns
  4. pr_kor_sith_obelisk.glb      -- Cracked red-obsidian Valley of the Dark Lords monolith + ember runes
  5. pr_kor_tomb_brazier.glb      -- Corroded bronze Sith funeral brazier / sarcophagus plinth
  6. pr_kor_salvage_rig.glb       -- Sandblasted Czerka archaeological tripod / floodlight (Aurebesh CZERKA)

Usage:
  python tools/assets/build_dantooine_korriban_overhaul.py --check-layout --write-toml
  "C:\Program Files\Blender Foundation\Blender 4.5\blender.exe" --background -t 4 \
      --python-exit-code 1 --python tools/assets/build_dantooine_korriban_overhaul.py -- \
      --pack-dir "<worktree>/pack"
"""

from __future__ import annotations

import argparse
import math
import struct
import sys
import tempfile
from pathlib import Path

import numpy as np

_ASSETS_DIR = str(Path(__file__).resolve().parent)
if _ASSETS_DIR not in sys.path:
    sys.path.insert(0, _ASSETS_DIR)


# ============================================================================
# 1. Verified Retail Ground-Truth Placement Table (601/605/650dan, 701/702kor)
#    Every placement verified >= 1.45 m clear of ALL walkable .wok triangles
#    across every room in its module, >= 5.5 m clear of all Doors & Triggers,
#    and >= 4.4 m clear of ALL Creatures, Placeables & Waypoints (protecting
#    Mikal, Zherron, Akkere, Khoonda defenders, Enclave doors, Jedi Masters
#    Council ring in 650dan, Darth Sion & Vash in 702kor, and Sith Academy
#    gate / Ebon Hawk pad in 701kor).
# ============================================================================

ROOM_ORIGINS: dict[tuple[str, str], tuple[float, float, float]] = {
    # Dantooine 601dan (Khoonda Plains)
    ("601dan", "601dana"): (349.910, 323.982, 0.000),
    ("601dan", "601danb"): (230.604, 323.982, 0.000),
    ("601dan", "601danc"): (107.770, 323.982, 0.000),
    ("601dan", "601danf"): (457.972, 323.982, 0.000),
    ("601dan", "601dang"): (569.425, 323.982, 0.000),
    # Dantooine 605dan (Jedi Enclave Courtyard)
    ("605dan", "605dana"): (225.000, 0.000, 0.000),
    ("605dan", "605danb"): (112.500, 0.000, 0.000),
    ("605dan", "605danc"): (37.500, 0.000, 0.000),
    ("605dan", "605dane"): (150.000, 0.000, 0.000),
    ("605dan", "605dani"): (178.517, 0.000, 0.000),
    # Dantooine 650dan (Rebuilt / Ruined Jedi Enclave)
    ("650dan", "650dan_03"): (81.750, 92.250, 5.000),
    ("650dan", "650dan_04"): (114.000, 92.250, 5.000),
    ("650dan", "650dan_12"): (68.250, 48.750, 5.000),
    ("650dan", "650dan_13"): (95.250, 48.750, 5.000),
    # Korriban 701kor (Valley of the Dark Lords)
    ("701kor", "701korb"): (-38.305, 113.205, 0.000),
    ("701kor", "701korc"): (21.219, 63.974, 0.000),
    ("701kor", "701kore"): (-38.305, 176.286, 0.000),
    # Korriban 702kor (Sith Academy)
    ("702kor", "702korp"): (128.250, 162.750, 0.000),
    ("702kor", "702korr"): (138.750, 52.500, 0.000),
    ("702kor", "702kor2b"): (80.149, 128.267, 0.000),
    ("702kor", "702kor2e"): (164.030, 96.220, 0.000),
    ("702kor", "702korx"): (162.000, 45.000, 0.000),
    ("702kor", "702kori"): (42.750, 79.500, 0.000),
    ("702kor", "702korl"): (43.538, 53.250, 0.000),
    ("702kor", "702korn"): (92.250, 53.250, 0.000),
}

# (module, room, resref, world_xyz, yaw_deg, note)
PLACEMENTS: list[tuple[str, str, str, tuple[float, float, float], float, str]] = [
    # --- 601dan: Khoonda Plains ---
    ("601dan", "601dana", "pr_dan_khoonda_relay", (307.00, 164.00, 15.60), -61.0, "Khoonda northwest perimeter ridge"),
    ("601dan", "601dana", "pr_dan_khoonda_relay", (394.00, 173.00, 18.46), -95.0, "Khoonda northeast lookout flank"),
    ("601dan", "601danb", "pr_dan_field_shrine", (261.00, 127.00, 7.06), -21.0, "West plains pastoral waystone"),
    ("601dan", "601danb", "pr_dan_field_shrine", (261.00, 184.00, 6.21), 18.0, "Northwestern road boundary stone"),
    ("601dan", "601danc", "pr_dan_field_shrine", (156.00, 194.00, 13.05), 6.0, "Western Enclave approach shrine"),
    ("601dan", "601danf", "pr_dan_khoonda_relay", (482.00, 155.00, 15.94), -37.0, "Eastern plains militia relay"),
    ("601dan", "601danf", "pr_dan_field_shrine", (443.00, 62.00, 15.82), 108.0, "Southeastern valley boundary stone"),
    ("601dan", "601dang", "pr_dan_field_shrine", (541.00, 128.00, 14.44), -50.0, "Crystal cave trail waystone"),

    # --- 605dan: Jedi Enclave Courtyard ---
    ("605dan", "605dana", "pr_dan_khoonda_relay", (305.00, 61.00, 6.02), -76.0, "South approach perimeter relay"),
    ("605dan", "605dana", "pr_dan_field_shrine", (320.00, 64.00, 4.86), 45.0, "Courtyard east approach shrine"),
    ("605dan", "605danb", "pr_dan_enclave_colonnade", (147.50, 192.00, 1.54), 62.0, "North courtyard shattered colonnade"),
    ("605dan", "605danc", "pr_dan_enclave_colonnade", (107.00, 112.00, 5.13), 153.0, "Enclave facade south broken arch"),
    ("605dan", "605danc", "pr_dan_enclave_colonnade", (143.00, 76.00, 1.77), -97.0, "Ruined forecourt fallen colonnade"),
    ("605dan", "605dane", "pr_dan_enclave_colonnade", (182.00, 168.00, 7.66), -20.0, "Central ridge shattered column"),
    ("605dan", "605dani", "pr_dan_field_shrine", (149.00, 59.00, 8.60), 131.0, "South-west Enclave terrace marker"),

    # --- 650dan: Rebuilt / Ruined Jedi Enclave Interior ---
    ("650dan", "650dan_03", "pr_dan_enclave_colonnade", (102.00, 86.50, 5.76), 124.0, "Central atrium east shattered arch"),
    ("650dan", "650dan_03", "pr_dan_enclave_colonnade", (66.00, 85.00, 4.80), 90.0, "Central atrium west ruined column"),
    ("650dan", "650dan_04", "pr_dan_enclave_colonnade", (120.50, 98.00, 7.52), -29.0, "East wing fractured colonnade"),
    ("650dan", "650dan_12", "pr_dan_field_shrine", (59.50, 56.50, 4.99), 102.0, "West sanctuary weathered waystone"),
    ("650dan", "650dan_13", "pr_dan_enclave_colonnade", (111.50, 50.50, 4.96), -26.0, "Council hall outer north colonnade"),

    # --- 701kor: Valley of the Dark Lords ---
    ("701kor", "701korb", "pr_kor_sith_obelisk", (89.50, 66.50, 12.52), 30.0, "Upper canyon east monolith"),
    ("701kor", "701korb", "pr_kor_tomb_brazier", (73.00, 54.50, 12.58), 167.0, "Shyrack ridge funeral brazier"),
    ("701kor", "701korb", "pr_kor_salvage_rig", (50.50, 48.50, 11.92), 2.0, "Czerka canyon excavation floodlight"),
    ("701kor", "701korc", "pr_kor_sith_obelisk", (43.50, 38.50, 12.10), 72.0, "Academy approach west Sith obelisk"),
    ("701kor", "701korc", "pr_kor_tomb_brazier", (52.50, 22.00, 12.60), -123.0, "Academy approach ritual brazier"),
    ("701kor", "701kore", "pr_kor_sith_obelisk", (113.00, 191.00, 0.74), -55.0, "Valley floor east Dark Lord monolith"),
    ("701kor", "701kore", "pr_kor_tomb_brazier", (47.00, 239.00, 0.00), 38.0, "Landing basin west funeral brazier"),
    ("701kor", "701kore", "pr_kor_salvage_rig", (107.00, 218.00, 0.05), -88.0, "Valley floor Czerka survey tripod"),

    # --- 702kor: Korriban Sith Academy ---
    ("702kor", "702korp", "pr_kor_sith_obelisk", (130.50, 155.50, 0.12), 15.0, "Entry hall east obsidian obelisk"),
    ("702kor", "702korp", "pr_kor_salvage_rig", (111.00, 136.00, 0.12), -176.0, "Entry vestibule Czerka floodlight"),
    ("702kor", "702korr", "pr_kor_tomb_brazier", (106.50, 63.50, 3.12), 132.0, "Central hub west ritual brazier"),
    ("702kor", "702korr", "pr_kor_tomb_brazier", (136.50, 63.50, 3.12), -92.0, "Central hub east ritual brazier"),
    ("702kor", "702kor2b", "pr_kor_sith_obelisk", (84.50, 116.00, 3.12), 40.0, "Library hall west monolith"),
    ("702kor", "702kor2e", "pr_kor_salvage_rig", (136.50, 107.00, 3.12), 10.0, "East wing archaeological floodlight"),
    ("702kor", "702korx", "pr_kor_tomb_brazier", (190.00, 40.00, 6.12), -138.0, "Training pit south funeral brazier"),
    ("702kor", "702kori", "pr_kor_tomb_brazier", (58.00, 67.00, 0.12), -171.0, "West barracks ritual brazier"),
    ("702kor", "702korl", "pr_kor_tomb_brazier", (62.50, 48.00, 0.12), -126.0, "Dormitory wing funeral brazier"),
    ("702kor", "702korn", "pr_kor_tomb_brazier", (84.50, 48.00, 0.12), -168.0, "South chamber ritual brazier"),
]

COLLIDER_BY_RESREF: dict[str, list[list[float]]] = {
    "pr_dan_enclave_colonnade": [[0.0, 0.0, 0.98, 0.72, 0.0, 0.0, 4.50]],
    "pr_dan_khoonda_relay": [[0.0, 0.0, 0.74, 0.68, 0.0, 0.0, 3.85]],
    "pr_dan_field_shrine": [[0.0, 0.0, 0.66, 0.60, 0.0, 0.0, 2.30]],
    "pr_kor_sith_obelisk": [[0.0, 0.0, 0.80, 0.80, 0.0, 0.0, 4.30]],
    "pr_kor_tomb_brazier": [[0.0, 0.0, 0.76, 0.76, 0.0, 0.0, 2.08]],
    "pr_kor_salvage_rig": [[0.0, 0.0, 0.78, 0.74, 0.0, 0.0, 2.58]],
}

# Canon Aurebesh Zerek ('Z') addition to supplement build_env_pbr_lib.AUREBESH
EXTRA_AUREBESH: dict[str, list[tuple[tuple[float, float], tuple[float, float]]]] = {
    "Z": [
        ((0.16, 0.86), (0.84, 0.86)),
        ((0.84, 0.86), (0.16, 0.14)),
        ((0.16, 0.14), (0.84, 0.14)),
        ((0.46, 0.50), (0.84, 0.50)),
    ],
}


def emit_toml_text() -> str:
    lines = [
        "# ==============================================================================",
        "# Wave 5B: Dantooine (601dan/605dan/650dan) & Korriban (701kor/702kor) Overhaul",
        "# Declarative [[room_replacements]] fragment for pack/env_models.toml integration.",
        "#",
        "# Verified against retail KOTOR II .lyt, .wok, and .git files:",
        "#   - Every placement is >= 1.45 m clear of ALL walkable .wok triangles across",
        "#     every room in its module (exceeding the 1.20 m clearance floor).",
        "#   - Every placement is >= 5.5 m clear of all Doors & Triggers and >= 4.4 m",
        "#     clear of all Creatures, Placeables & Waypoints (100% clear of Mikal,",
        "#     Khoonda defenders, Jedi Enclave doors, 650dan Council ring, Darth Sion,",
        "#     Vash, Ebon Hawk landing pad, and Sith Academy entrance gate).",
        "#   - Offsets are strictly ROOM-RELATIVE (world_pos - room_origin).",
        "# ==============================================================================",
        "",
    ]
    for mod, room, resref, wpos, yaw, note in PLACEMENTS:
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


def _find_retail_game_dir() -> Path | None:
    candidates = [
        Path(r"C:\Program Files (x86)\Steam\steamapps\common\Knights of the Old Republic II"),
        Path(r"D:\SteamLibrary\steamapps\common\Knights of the Old Republic II"),
    ]
    for c in candidates:
        if (c / "chitin.key").is_file():
            return c
    return None


def check_layout_against_retail() -> int:
    """Verifies all 38 placements against live retail .lyt/.wok/.git geometry (read-only)."""
    valid_mods = {"601dan", "605dan", "650dan", "701kor", "702kor"}
    for mod, room, resref, _, _, _ in PLACEMENTS:
        assert mod in valid_mods, f"Unexpected module {mod}"
        assert (mod, room) in ROOM_ORIGINS, f"Missing ROOM_ORIGINS for {mod}/{room}"
        assert len(resref) <= 28, f"Resref too long: {resref}"

    game = _find_retail_game_dir()
    if game is None:
        print("[LAYOUT WARN] Retail KOTOR II install not found; checked static invariants only.")
        return 0

    nonwalk = {0, 2, 7, 8, 13}
    key_bytes = (game / "chitin.key").read_bytes()
    bc, kc, ft, kt = struct.unpack_from("<4I", key_bytes, 8)
    bifs = []
    for i in range(bc):
        _, no, ns, _ = struct.unpack_from("<IIHH", key_bytes, ft + i * 12)
        bifs.append(game / key_bytes[no : no + ns].rstrip(b"\x00").decode("ascii", "ignore").replace("\\", "/"))
    key_idx = {}
    for i in range(kc):
        p = kt + i * 22
        rr = key_bytes[p : p + 16].rstrip(b"\x00").decode("ascii", "ignore").lower()
        rt, rid = struct.unpack_from("<HI", key_bytes, p + 16)
        key_idx[(rr, rt)] = (bifs[rid >> 20], rid & 0xFFFFF)
    bif_cache = {}

    def read_bif(rr: str, rt: int) -> bytes | None:
        hit = key_idx.get((rr.lower(), rt))
        if not hit:
            return None
        bp, vi = hit
        if bp not in bif_cache:
            b = bp.read_bytes()
            vc, _, vo = struct.unpack_from("<3I", b, 8)
            bif_cache[bp] = (b, vc, vo)
        b, vc, vo = bif_cache[bp]
        if vi >= vc:
            return None
        _, ro, rs, _ = struct.unpack_from("<4I", b, vo + vi * 16)
        return b[ro : ro + rs]

    def read_rim(path: Path) -> dict[tuple[str, int], bytes]:
        if not path.is_file():
            return {}
        b = path.read_bytes()
        cnt, off = struct.unpack_from("<II", b, 12)
        out = {}
        for i in range(cnt):
            p = off + i * 32
            rr = b[p : p + 16].rstrip(b"\x00").decode("ascii", "ignore").lower()
            rt = struct.unpack_from("<H", b, p + 16)[0]
            ro, rs = struct.unpack_from("<II", b, p + 24)
            out[(rr, rt)] = b[ro : ro + rs]
        return out

    def parse_git_pts(raw: bytes) -> tuple[list[tuple[float, float]], list[tuple[float, float]]]:
        if not raw or raw[:8] != b"GIT V3.2":
            return [], []
        st_off, _, fd_off, _, lb_off, _, _, _, fi_off, _, li_off, _ = struct.unpack_from("<12I", raw, 8)

        def gl(i):
            return raw[lb_off + i * 16 : lb_off + (i + 1) * 16].rstrip(b"\x00").decode("ascii", "ignore")

        def gs(si):
            _, di, fc = struct.unpack_from("<3I", raw, st_off + si * 12)
            f = {}
            if fc == 1:
                ft_, li_, v_ = struct.unpack_from("<3I", raw, fd_off + di * 12)
                f[gl(li_)] = (ft_, v_)
            elif fc > 1:
                for k in range(fc):
                    fi_ = struct.unpack_from("<I", raw, fi_off + di + k * 4)[0]
                    ft_, li_, v_ = struct.unpack_from("<3I", raw, fd_off + fi_ * 12)
                    f[gl(li_)] = (ft_, v_)
            return f

        def rf(v):
            return struct.unpack("<f", struct.pack("<I", v))[0]

        def rl(v):
            c = struct.unpack_from("<I", raw, li_off + v)[0]
            return list(struct.unpack_from(f"<{c}I", raw, li_off + v + 4))

        root = gs(0)
        dts, others = [], []
        for ln, kx, ky, is_dt in [
            ("Door List", "X", "Y", True),
            ("TriggerList", "XPosition", "YPosition", True),
            ("Creature List", "XPosition", "YPosition", False),
            ("Placeable List", "X", "Y", False),
            ("WaypointList", "XPosition", "YPosition", False),
        ]:
            if ln not in root:
                continue
            for si in rl(root[ln][1]):
                sf = gs(si)
                if kx in sf and ky in sf:
                    pt = (rf(sf[kx][1]), rf(sf[ky][1]))
                    (dts if is_dt else others).append(pt)
        return dts, others

    def pt_seg_d2(px, py, ax, ay, bx, by):
        vx, vy = bx - ax, by - ay
        l2 = vx * vx + vy * vy
        if l2 < 1e-12:
            return (px - ax) ** 2 + (py - ay) ** 2
        t = max(0.0, min(1.0, ((px - ax) * vx + (py - ay) * vy) / l2))
        dx, dy = px - (ax + t * vx), py - (ay + t * vy)
        return dx * dx + dy * dy

    def pt_tri_d2(px, py, tri):
        (ax, ay, _), (bx, by, _), (cx, cy, _) = tri
        d1 = (px - bx) * (ay - by) - (ax - bx) * (py - by)
        d2 = (px - cx) * (by - cy) - (bx - cx) * (py - cy)
        d3 = (px - ax) * (cy - ay) - (cx - ax) * (py - ay)
        if not (((d1 < 0) or (d2 < 0) or (d3 < 0)) and ((d1 > 0) or (d2 > 0) or (d3 > 0))):
            return 0.0
        return min(
            pt_seg_d2(px, py, ax, ay, bx, by),
            pt_seg_d2(px, py, bx, by, cx, cy),
            pt_seg_d2(px, py, cx, cy, ax, ay),
        )

    mod_cache = {}
    min_wd = 999.0
    min_dt = 999.0
    min_ot = 999.0

    for mod, room, resref, wpos, _, _ in PLACEMENTS:
        if mod not in mod_cache:
            rim = {
                **read_rim(game / "modules" / f"{mod}.rim"),
                **read_rim(game / "modules" / f"{mod}_s.rim"),
            }
            lyt = next((r for (_, t), r in rim.items() if t == 3000), None) or read_bif(mod, 3000)
            git = next((r for (_, t), r in rim.items() if t == 2023), None) or read_bif(mod, 2023)
            assert lyt is not None, f"Missing LYT for {mod}"
            rooms_lyt = {}
            lines = lyt.decode("ascii", "ignore").splitlines()
            i = 0
            while i < len(lines):
                if lines[i].strip().startswith("roomcount "):
                    for _ in range(int(lines[i].strip().split()[1])):
                        i += 1
                        p = lines[i].strip().split()
                        rooms_lyt[p[0].lower()] = (float(p[1]), float(p[2]), float(p[3]))
                i += 1
            tris = []
            for rn in rooms_lyt:
                raw = rim.get((rn, 2016)) or read_bif(rn, 2016)
                if not raw or len(raw) < 136 or raw[:8] != b"BWM V1.0":
                    continue
                vc, vo, fc, fo, mat_off = struct.unpack_from("<5I", raw, 72)
                verts = [struct.unpack_from("<3f", raw, vo + j * 12) for j in range(vc)]
                mats = struct.unpack_from(f"<{fc}I", raw, mat_off)
                for j in range(fc):
                    if mats[j] in nonwalk:
                        continue
                    a, b_, c = struct.unpack_from("<3I", raw, fo + j * 12)
                    if a < vc and b_ < vc and c < vc:
                        tris.append((verts[a], verts[b_], verts[c]))
            dts, others = parse_git_pts(git)
            mod_cache[mod] = (rooms_lyt, tris, dts, others)

        rooms_lyt, tris, dts, others = mod_cache[mod]
        assert room in rooms_lyt, f"Room {room} not in retail {mod}.lyt"
        rx, ry, rz = ROOM_ORIGINS[(mod, room)]
        lrx, lry, lrz = rooms_lyt[room]
        assert abs(rx - lrx) < 0.01 and abs(ry - lry) < 0.01 and abs(rz - lrz) < 0.01, (
            f"Room origin mismatch for {mod}/{room}: {(rx, ry, rz)} vs {(lrx, lry, lrz)}"
        )

        wd = math.sqrt(min(pt_tri_d2(wpos[0], wpos[1], t) for t in tris))
        dd = min((math.hypot(wpos[0] - x, wpos[1] - y) for x, y in dts), default=99.0)
        od = min((math.hypot(wpos[0] - x, wpos[1] - y) for x, y in others), default=99.0)
        min_wd = min(min_wd, wd)
        min_dt = min(min_dt, dd)
        min_ot = min(min_ot, od)
        assert wd >= 1.45, f"{mod}/{room} {resref} violates walkmesh clearance: {wd:.2f} m"
        assert dd >= 5.50, f"{mod}/{room} {resref} too close to door/trigger: {dd:.2f} m"
        assert od >= 4.40, f"{mod}/{room} {resref} too close to GIT creature/placeable/wp: {od:.2f} m"

    print(
        f"[LAYOUT PASS] Verified all {len(PLACEMENTS)} placements across 5 Dantooine/Korriban modules "
        f"(min walk_d={min_wd:.2f} m >= 1.45 m, min door/trig_d={min_dt:.2f} m >= 5.50 m, "
        f"min git_d={min_ot:.2f} m >= 4.40 m)."
    )
    return 0


# ============================================================================
# 2. Procedural 3951 BBY Weathered PBR Textures & Hero Builders (Blender 4.5)
# ============================================================================

def build_all_glbs(pack_dir: Path, only_stems: set[str] | None = None) -> None:
    import bmesh
    import bpy
    from mathutils import Euler, Matrix, Vector

    import build_env_pbr_lib as pbr
    from build_env_pbr_lib import (
        _draw_seg,
        _merge_sub,
        add_beveled_box,
        add_clasp_latch,
        add_curved_foliage_card,
        add_cylinder,
        add_lathe,
        add_louver_vent,
        add_octa_prism,
        add_quad_panel,
        add_swept_polyline,
        add_torus_ring,
        add_tube_between,
        auto_box_uv,
        brushed_noise,
        clear_scene,
        dilate_cutout_rgb,
        ensure_positive_uvs,
        export_odyssey_glb,
        fbm,
        height_to_normal,
        make_mesh_obj,
        make_pbr_mat,
        render_aurebesh_text,
    )

    # Register authentic canon Aurebesh Zerek ('Z') for CZERKA stencil signage
    pbr.AUREBESH.update(EXTRA_AUREBESH)

    models_dir = pack_dir / "models"
    models_dir.mkdir(parents=True, exist_ok=True)

    # --- Reusable High-Craft Procedural BMesh Helpers ---

    def add_pipe_curve(
        bm: bmesh.types.BMesh,
        pts: list[tuple[float, float, float]],
        radius: float,
        segs: int = 12,
        uv_scale: float = 1.6,
    ) -> None:
        sub = bmesh.new()
        raw = [Vector(p) for p in pts]
        vecs: list[Vector] = []
        for idx in range(len(raw) - 1):
            a, b = raw[idx], raw[idx + 1]
            for s in range(3):
                vecs.append(a.lerp(b, s / 3.0))
        vecs.append(raw[-1])
        rings: list[list[bmesh.types.BMVert]] = []
        tang_prev = (vecs[1] - vecs[0]).normalized()
        up_init = Vector((0.0, 1.0, 0.0)) if abs(tang_prev.z) > 0.85 else Vector((0.0, 0.0, 1.0))
        side_v = tang_prev.cross(up_init).normalized()
        up_v = side_v.cross(tang_prev).normalized()
        for k, p in enumerate(vecs):
            if k == 0:
                tang = (vecs[1] - vecs[0]).normalized()
            elif k == len(vecs) - 1:
                tang = (vecs[-1] - vecs[-2]).normalized()
            else:
                tang = ((vecs[k] - vecs[k - 1]).normalized() + (vecs[k + 1] - vecs[k]).normalized())
                tang = tang.normalized() if tang.length > 1e-4 else tang_prev
            rot_q = tang_prev.rotation_difference(tang)
            side_v = (rot_q @ side_v).normalized()
            up_v = side_v.cross(tang).normalized()
            tang_prev = tang
            ring = []
            for j in range(segs):
                a = (j / segs) * math.tau
                ring.append(sub.verts.new(p + side_v * (radius * math.cos(a)) + up_v * (radius * math.sin(a))))
            rings.append(ring)
        for k in range(len(rings) - 1):
            r0, r1 = rings[k], rings[k + 1]
            for j in range(segs):
                jn = (j + 1) % segs
                sub.faces.new([r0[j], r0[jn], r1[jn], r1[j]])
        sub.faces.new(list(reversed(rings[0])))
        sub.faces.new(rings[-1])
        bmesh.ops.recalc_face_normals(sub, faces=sub.faces)
        auto_box_uv(sub, scale=uv_scale)
        _merge_sub(bm, sub)

    def add_sculpted_rock(
        bm: bmesh.types.BMesh,
        center: tuple[float, float, float],
        radii: tuple[float, float, float],
        subdiv: int = 2,
        seed: int = 11,
        flatten_bottom: bool = True,
        uv_scale: float = 0.9,
    ) -> None:
        sub = bmesh.new()
        bmesh.ops.create_icosphere(sub, subdivisions=subdiv, radius=1.0)
        for v in sub.verts:
            d = v.co.normalized()
            w1 = math.sin(d.x * 3.4 + seed) * math.cos(d.y * 2.9 - seed * 0.7) * math.sin(d.z * 3.1 + 0.5)
            w2 = math.sin(d.x * 6.8 - d.y * 5.7 + seed * 1.4) * math.cos(d.z * 6.1 + d.x * 3.2)
            disp = 1.0 + 0.22 * w1 + 0.09 * w2
            x = d.x * radii[0] * disp
            y = d.y * radii[1] * disp
            z = d.z * radii[2] * disp
            if flatten_bottom and z < -radii[2] * 0.35:
                z = -radii[2] * 0.35 + (z + radii[2] * 0.35) * 0.15
            v.co = Vector((center[0] + x, center[1] + y, center[2] + z))
        bmesh.ops.recalc_face_normals(sub, faces=sub.faces)
        auto_box_uv(sub, scale=uv_scale)
        _merge_sub(bm, sub)

    def add_fluted_broken_column(
        bm_marble: bmesh.types.BMesh,
        bm_scorch: bmesh.types.BMesh,
        center_xy: tuple[float, float],
        z0: float,
        z_top_base: float,
        radius: float,
        n_flutes: int = 16,
        segs_per_flute: int = 4,
        z_rings: int = 14,
        break_tilt: tuple[float, float] = (0.34, 0.22),
    ) -> None:
        """Sculpts a classical fluted marble column shaft with jagged orbital-bombardment sheared top."""
        sub = bmesh.new()
        n_ang = n_flutes * segs_per_flute
        rings: list[list[bmesh.types.BMVert]] = []
        top_z_profile: list[float] = []
        for i in range(n_ang):
            th = (i / n_ang) * math.tau
            jag = (
                break_tilt[0] * math.cos(th - 0.55)
                + break_tilt[1] * math.sin(th * 2.0 + 0.9)
                + 0.11 * math.sin(th * 5.0 - 0.4)
                + 0.06 * math.cos(th * 7.0 + 1.1)
            )
            top_z_profile.append(z_top_base + jag)

        for k in range(z_rings + 1):
            t = k / z_rings
            ring = []
            # Classic subtle entasis taper
            taper = 1.0 - 0.07 * t
            for i in range(n_ang):
                th = (i / n_ang) * math.tau
                flute_s = max(0.0, math.sin(th * n_flutes)) ** 0.72
                # Flutes stop cleanly above base collar and before broken rim edge
                flute_env = math.sin(min(1.0, max(0.0, (t - 0.04) / 0.92)) * math.pi) ** 0.35
                r = radius * taper - (radius * 0.088) * flute_s * flute_env
                if k == z_rings:
                    # Slight chipped inward shear on top rim
                    r *= 0.965
                z = z0 + t * (top_z_profile[i] - z0)
                ring.append(sub.verts.new(Vector((center_xy[0] + r * math.cos(th), center_xy[1] + r * math.sin(th), z))))
            rings.append(ring)

        for k in range(z_rings):
            for i in range(n_ang):
                ni = (i + 1) % n_ang
                sub.faces.new([rings[k][i], rings[k][ni], rings[k + 1][ni], rings[k + 1][i]])

        # Bottom flat cap
        v_bot = sub.verts.new(Vector((center_xy[0], center_xy[1], z0)))
        for i in range(n_ang):
            ni = (i + 1) % n_ang
            sub.faces.new([rings[0][ni], rings[0][i], v_bot])

        bmesh.ops.recalc_face_normals(sub, faces=sub.faces)
        auto_box_uv(sub, scale=0.68)
        _merge_sub(bm_marble, sub)

        # Watertight jagged fractured stone cap closing the broken top rim (zero red backfaces!)
        # Connect outer column rim (`rings[-1]`) cleanly inward to a recessed jagged bowl (`inner_v -> v_mid`)
        # directly inside `bm_marble` / `bm_scorch` using outward-facing upward normals only.
        cap = bmesh.new()
        outer_top = []
        outer_lip = []
        inner_v = []
        for i in range(n_ang):
            th = (i / n_ang) * math.tau
            flute_s = max(0.0, math.sin(th * n_flutes)) ** 0.72
            r_o = (radius * 0.93 - radius * 0.088 * flute_s * 0.25) * 0.965
            r_m = radius * 0.56
            zt = top_z_profile[i]
            outer_top.append(cap.verts.new(Vector((center_xy[0] + r_o * math.cos(th), center_xy[1] + r_o * math.sin(th), zt))))
            outer_lip.append(cap.verts.new(Vector((center_xy[0] + r_o * 0.92 * math.cos(th), center_xy[1] + r_o * 0.92 * math.sin(th), zt - 0.04))))
            zi = zt - 0.11 + 0.045 * math.sin(th * 3.0 + 0.6)
            inner_v.append(cap.verts.new(Vector((center_xy[0] + r_m * math.cos(th), center_xy[1] + r_m * math.sin(th), zi))))
        v_mid = cap.verts.new(Vector((center_xy[0], center_xy[1], z_top_base - 0.12)))
        for i in range(n_ang):
            ni = (i + 1) % n_ang
            cap.faces.new([outer_top[i], outer_top[ni], outer_lip[ni], outer_lip[i]])
            cap.faces.new([outer_lip[i], outer_lip[ni], inner_v[ni], inner_v[i]])
            cap.faces.new([inner_v[i], inner_v[ni], v_mid])
        # Verify strictly upward (+Z) face normals (never run recalc_face_normals on an open bowl cap!)
        for f in cap.faces:
            f.normal_update()
            if f.normal.z < 0.0:
                f.normal_flip()
        auto_box_uv(cap, scale=0.85)
        _merge_sub(bm_scorch, cap)

    def add_tapered_prism_4(
        bm: bmesh.types.BMesh,
        z0: float,
        z1: float,
        w0: tuple[float, float],
        w1: tuple[float, float],
        chamfer: float = 0.14,
        center_xy: tuple[float, float] = (0.0, 0.0),
        uv_scale: float = 0.55,
    ) -> None:
        """Builds a crisp chamfered-corner architectural obelisk/stele frustum."""
        sub = bmesh.new()

        def ring_pts(wx, wy, z):
            hx, hy = wx * 0.5, wy * 0.5
            c = min(hx, hy) * chamfer
            cx, cy = center_xy
            return [
                (cx - hx + c, cy - hy, z),
                (cx + hx - c, cy - hy, z),
                (cx + hx, cy - hy + c, z),
                (cx + hx, cy + hy - c, z),
                (cx + hx - c, cy + hy, z),
                (cx - hx + c, cy + hy, z),
                (cx - hx, cy + hy - c, z),
                (cx - hx, cy - hy + c, z),
            ]

        r0 = [sub.verts.new(Vector(p)) for p in ring_pts(w0[0], w0[1], z0)]
        r1 = [sub.verts.new(Vector(p)) for p in ring_pts(w1[0], w1[1], z1)]
        n = len(r0)
        for i in range(n):
            ni = (i + 1) % n
            sub.faces.new([r0[i], r0[ni], r1[ni], r1[i]])
        sub.faces.new(list(reversed(r0)))
        sub.faces.new(r1)
        bmesh.ops.recalc_face_normals(sub, faces=sub.faces)
        auto_box_uv(sub, scale=uv_scale)
        _merge_sub(bm, sub)

    def render_sith_runes_atlas(h: int, w: int) -> np.ndarray:
        """Procedural angular ancient Sith geometric rune inscription strip (ZERO English letters!)."""
        yy, xx = np.mgrid[0:h, 0:w].astype(np.float32)
        yy = 1.0 - (yy / h)
        xx /= w
        canvas = np.zeros((h, w), dtype=np.float32)
        # 5 distinct stacked angular Ur-Kittat-inspired geometric sigils
        sigils = [
            [((0.25, 0.90), (0.50, 0.96)), ((0.50, 0.96), (0.75, 0.90)), ((0.50, 0.96), (0.50, 0.82)), ((0.30, 0.85), (0.70, 0.85))],
            [((0.24, 0.76), (0.76, 0.66)), ((0.76, 0.76), (0.24, 0.66)), ((0.50, 0.78), (0.50, 0.64)), ((0.34, 0.64), (0.66, 0.64))],
            [((0.28, 0.56), (0.50, 0.60)), ((0.50, 0.60), (0.72, 0.56)), ((0.72, 0.56), (0.50, 0.44)), ((0.50, 0.44), (0.28, 0.56)), ((0.50, 0.58), (0.50, 0.46))],
            [((0.24, 0.38), (0.76, 0.38)), ((0.32, 0.38), (0.50, 0.26)), ((0.68, 0.38), (0.50, 0.26)), ((0.50, 0.38), (0.50, 0.22))],
            [((0.26, 0.18), (0.50, 0.12)), ((0.50, 0.12), (0.74, 0.18)), ((0.34, 0.10), (0.66, 0.10)), ((0.50, 0.18), (0.50, 0.04))],
        ]
        for segs in sigils:
            for p0, p1 in segs:
                _draw_seg(canvas, xx, yy, p0, p1, 0.022, softness=0.45)
        return np.clip(canvas, 0.0, 1.0)

    def build_fern_card_textures() -> tuple[np.ndarray, np.ndarray, np.ndarray]:
        """512x512 RGBA pastoral Dantooine fern/ivy frond botanical card with alpha-bleed dilation."""
        S = 512
        yy, xx = np.mgrid[0:S, 0:S].astype(np.float32)
        u = xx / S
        v = 1.0 - (yy / S)  # 0 at stem base -> 1 at frond tip
        n1 = fbm(S, S, 409, 5)
        n2 = fbm(S, S, 419, 4)

        # Central gently arched rachis stem
        stem_x = 0.50 + 0.035 * np.sin(v * math.pi * 1.15)
        d_stem = np.abs(u - stem_x)
        stem_w = 0.016 * (1.0 - 0.65 * v)
        stem_mask = np.clip((stem_w - d_stem) / 0.004, 0.0, 1.0) * (v > 0.03) * (v < 0.96)

        # 9 pairs of serrated pastoral fern pinnae leaflets
        leaf_mask = np.zeros((S, S), dtype=np.float32)
        vein_h = np.zeros((S, S), dtype=np.float32)
        for i in range(9):
            t = 0.10 + i * 0.095
            env = math.sin(min(1.0, (t + 0.08) * 0.96) * math.pi)
            llen = 0.10 + 0.31 * env
            lwid = 0.034 + 0.026 * env
            for side in (-1.0, 1.0):
                ang = side * (0.58 - 0.18 * t)
                ca, sa = math.cos(ang), math.sin(ang)
                sx0 = 0.50 + 0.035 * math.sin(t * math.pi * 1.15)
                dx = (u - sx0) * side
                dy = v - t
                # Project along leaflet axis pointing outward and slightly tipward
                along = dx * math.cos(0.38) + dy * math.sin(0.38)
                perp = -dx * math.sin(0.38) + dy * math.cos(0.38)
                lt = along / max(llen, 1e-4)
                in_len = (lt >= 0.0) & (lt <= 1.0)
                w_prof = lwid * np.maximum(0.0, np.sin(np.clip(lt, 0.0, 1.0) * math.pi)) ** 0.72 * (1.0 + 0.14 * np.sin(lt * 18.0))
                d_l = np.abs(perp) - w_prof
                m_l = np.where(in_len, np.clip(-d_l / 0.006, 0.0, 1.0), 0.0)
                leaf_mask = np.maximum(leaf_mask, m_l)
                vein = np.where(in_len, np.clip((0.006 - np.abs(perp)) / 0.006, 0.0, 1.0), 0.0)
                vein_h = np.maximum(vein_h, vein * m_l)
        # Terminal tip leaflet
        dx_t = np.abs(u - (0.50 + 0.035 * math.sin(0.92 * math.pi * 1.15)))
        dy_t = (v - 0.86) / 0.12
        tip_in = (dy_t >= 0.0) & (dy_t <= 1.0)
        tip_w = 0.065 * np.maximum(0.0, np.sin(np.clip(dy_t, 0.0, 1.0) * math.pi)) ** 0.75
        leaf_mask = np.maximum(leaf_mask, np.where(tip_in, np.clip((tip_w - dx_t) / 0.006, 0.0, 1.0), 0.0))

        alpha = np.clip(np.maximum(leaf_mask, stem_mask), 0.0, 1.0)
        # Natural Dantooine sunlit olive-emerald & warm golden tips (never neon green!)
        r = 0.16 + 0.14 * v + 0.08 * n1 + 0.04 * vein_h + 0.05 * stem_mask
        g = 0.28 + 0.15 * v + 0.09 * n1 + 0.05 * vein_h - 0.04 * stem_mask
        b = 0.10 + 0.05 * n2 + 0.02 * vein_h
        rgb = np.clip(np.stack([r, g, b], axis=-1), 0.0, 1.0)
        rgb = dilate_cutout_rgb(rgb, alpha, passes=14)
        rgba = np.concatenate([np.clip(rgb, 0.0, 1.0), alpha[:, :, None]], axis=-1).astype(np.float32)

        h_map = np.clip(0.45 + 0.28 * leaf_mask + 0.18 * vein_h + 0.15 * stem_mask + 0.08 * n2, 0.0, 1.0)
        nrm = height_to_normal(h_map, 2.2)
        orm = np.stack([
            np.clip(0.84 + 0.14 * v - 0.12 * (1.0 - n1), 0.55, 1.0),
            np.clip(0.68 + 0.18 * (1.0 - n1) - 0.08 * vein_h, 0.45, 0.90),
            np.zeros((S, S), dtype=np.float32),
        ], axis=-1).astype(np.float32)
        return rgba, nrm, orm

    # ========================================================================
    # PROP 1: pr_dan_enclave_colonnade.glb
    # ========================================================================
    def build_dan_enclave_colonnade(tmp_dir: Path) -> list[bpy.types.Object]:
        S = 512
        yy, xx = np.mgrid[0:S, 0:S].astype(np.float32) / S
        n1 = fbm(S, S, 101, 5)
        n2 = fbm(S, S, 107, 4)
        n_v = brushed_noise(S, S, 113, horiz=False)

        # Warm Dantooine ivory-cream Jedi Enclave marble with ashlar joints, rain grime & moss traces
        seam_y = (np.abs((yy * 4.0) % 1.0 - 0.5) > 0.486).astype(np.float32)
        seam_x = (np.abs(((xx * 2.0 + 0.5 * np.floor(yy * 4.0)) % 1.0) - 0.5) > 0.488).astype(np.float32)
        seams = np.maximum(seam_y, seam_x)
        veins = np.clip(1.0 - np.abs(np.sin((xx * 5.0 + yy * 3.0 + n1 * 2.6) * math.pi)) / 0.18, 0.0, 1.0) * 0.42
        damp = np.clip((n2 - 0.50) * 2.4, 0.0, 1.0) * (0.4 + 0.6 * n_v)
        h_m = np.clip(0.58 + 0.14 * n1 - 0.36 * seams - 0.08 * veins, 0.0, 1.0)
        m_rgb = np.stack([
            0.74 + 0.08 * n1 - 0.16 * seams - 0.14 * damp - 0.08 * veins,
            0.70 + 0.07 * n1 - 0.15 * seams - 0.10 * damp - 0.08 * veins,
            0.60 + 0.06 * n1 - 0.13 * seams - 0.14 * damp - 0.06 * veins,
        ], axis=-1)
        m_orm = np.stack([
            np.clip(0.95 - 0.42 * seams - 0.14 * damp, 0.38, 1.0),
            np.clip(0.56 + 0.24 * damp + 0.14 * seams + 0.08 * (1.0 - n1), 0.38, 0.92),
            np.zeros((S, S), dtype=np.float32),
        ], axis=-1)
        mat_marble = make_pbr_mat("dan_enclave_marble", tmp_dir, np.clip(m_rgb, 0, 1), height_to_normal(h_m, 2.8), m_orm)

        # Orbital-bombardment scorched fractured stone
        ns = fbm(S, S, 127, 5)
        sc_rgb = np.stack([
            0.16 + 0.14 * ns,
            0.14 + 0.12 * ns,
            0.12 + 0.10 * ns,
        ], axis=-1)
        sc_orm = np.stack([
            np.clip(0.84 - 0.28 * (1.0 - ns), 0.36, 1.0),
            np.clip(0.82 + 0.14 * (1.0 - ns), 0.72, 0.96),
            np.zeros((S, S), dtype=np.float32),
        ], axis=-1)
        mat_scorch = make_pbr_mat("dan_blast_scorch", tmp_dir, np.clip(sc_rgb, 0, 1), height_to_normal(ns, 3.6), sc_orm)

        # Tarnished Jedi Temple bronze inlay collar
        S2 = 256
        nb = fbm(S2, S2, 137, 4)
        bb = brushed_noise(S2, S2, 149, horiz=True)
        br_rgb = np.stack([0.62 + 0.14 * bb - 0.10 * (1.0 - nb), 0.48 + 0.11 * bb - 0.08 * (1.0 - nb), 0.26 + 0.06 * bb], axis=-1)
        br_orm = np.stack([np.clip(0.86 + 0.12 * nb, 0.50, 1.0), np.clip(0.30 + 0.22 * (1.0 - bb), 0.18, 0.58), np.full((S2, S2), 0.88, dtype=np.float32)], axis=-1)
        mat_bronze = make_pbr_mat("dan_jedi_bronze", tmp_dir, np.clip(br_rgb, 0, 1), height_to_normal(0.5 + 0.2 * bb, 1.8), br_orm)

        # Velvety pastoral moss cushions
        nm = fbm(S2, S2, 157, 5)
        ms_rgb = np.stack([0.18 + 0.10 * nm, 0.28 + 0.12 * nm, 0.12 + 0.05 * nm], axis=-1)
        ms_orm = np.stack([np.clip(0.82 + 0.16 * nm, 0.45, 1.0), np.clip(0.84 + 0.12 * (1.0 - nm), 0.72, 0.96), np.zeros((S2, S2), dtype=np.float32)], axis=-1)
        mat_moss = make_pbr_mat("dan_enclave_moss", tmp_dir, np.clip(ms_rgb, 0, 1), height_to_normal(nm, 3.0), ms_orm)

        f_rgba, f_nrm, f_orm = build_fern_card_textures()
        mat_fronds = make_pbr_mat(
            "dan_moss_fronds", tmp_dir, f_rgba, f_nrm, f_orm,
            alpha_mode="MASK", alpha_cutoff=0.45, double_sided=True,
        )

        bm_marble, bm_scorch, bm_bronze, bm_moss, bm_fronds = (bmesh.new() for _ in range(5))

        # 3-tier chamfered octagonal marble plinth
        add_octa_prism(bm_marble, (0.0, 0.0, 0.16), (1.88, 1.44), 0.32, chamfer=0.28, bevel=0.025)
        add_octa_prism(bm_marble, (0.0, 0.0, 0.44), (1.52, 1.24), 0.28, chamfer=0.30, bevel=0.022)
        add_lathe(
            bm_marble,
            [(0.66, 0.56), (0.68, 0.64), (0.60, 0.72), (0.63, 0.79), (0.55, 0.88)],
            segs=28, center=(-0.22, 0.0, 0.0), cyl_uv=True,
        )
        # Tarnished Jedi bronze collar rings at plinth waist and broken capital
        add_torus_ring(bm_bronze, (-0.22, 0.0, 0.78), 0.58, 0.045, major_segs=28, minor_segs=10)
        add_beveled_box(bm_bronze, (0.0, -0.63, 0.44), (0.72, 0.05, 0.11), bevel=0.012)
        add_beveled_box(bm_bronze, (0.0, 0.63, 0.44), (0.72, 0.05, 0.11), bevel=0.012)

        # Primary 16-flute classical column shaft sheared jaggedly at top by bombardment
        add_fluted_broken_column(
            bm_marble, bm_scorch, center_xy=(-0.22, 0.0),
            z0=0.84, z_top_base=3.26, radius=0.52, n_flutes=16, break_tilt=(0.28, 0.14),
        )

        # Classical molded Jedi Enclave capital collar + true swept circular broken arch segment!
        add_octa_prism(bm_marble, (-0.22, 0.0, 2.52), (1.18, 1.12), 0.18, chamfer=0.22, bevel=0.022)
        add_beveled_box(bm_bronze, (-0.22, 0.0, 2.40), (1.14, 1.06, 0.08), bevel=0.014)

        # Swept classical temple arch springing cleanly from capital (-0.05, 0, 2.58) up into broken apex (+1.28, 0, 3.84)
        arch_center_x = 1.48
        arch_center_z = 2.42
        arch_r = 1.56
        arch_pts = []
        for s in range(9):
            ang = math.radians(176.0 - s * 11.0)  # sweeps smoothly from vertical springer up to ~88 deg broken fracture
            arch_pts.append((arch_center_x + arch_r * math.cos(ang), 0.0, arch_center_z + arch_r * math.sin(ang)))
        add_swept_polyline(bm_marble, arch_pts, wx=0.72, wy=0.42, up_hint=(0.0, 1.0, 0.0), uv_scale=0.65)
        # Molded outer extrados architrave trim rib + bronze accent rib along arch curve
        trim_pts = []
        for s in range(9):
            ang = math.radians(176.0 - s * 11.0)
            trim_pts.append((arch_center_x + (arch_r + 0.24) * math.cos(ang), 0.0, arch_center_z + (arch_r + 0.24) * math.sin(ang)))
        add_swept_polyline(bm_marble, trim_pts, wx=0.80, wy=0.14, up_hint=(0.0, 1.0, 0.0), uv_scale=0.70)
        bronze_pts = []
        for s in range(8):
            ang = math.radians(174.0 - s * 11.0)
            bronze_pts.append((arch_center_x + (arch_r - 0.22) * math.cos(ang), 0.0, arch_center_z + (arch_r - 0.22) * math.sin(ang)))
        add_swept_polyline(bm_bronze, bronze_pts, wx=0.58, wy=0.07, up_hint=(0.0, 1.0, 0.0), uv_scale=0.80)
        # Crisp angular sheared blast-scorch fracture cap at broken arch tip
        tip_p = arch_pts[-1]
        add_beveled_box(bm_scorch, (tip_p[0] + 0.06, 0.0, tip_p[2] - 0.03), (0.26, 0.66, 0.36), bevel=0.02, rot_xyz=(0.0, 0.14, 0.08))
        add_beveled_box(bm_scorch, (tip_p[0] + 0.14, 0.12, tip_p[2] + 0.06), (0.18, 0.30, 0.20), bevel=0.015, rot_xyz=(0.12, 0.26, -0.18))

        # Secondary broken stub column / fallen drum seated beside plinth (+X)
        add_cylinder(bm_marble, (0.68, 0.12, 0.42), 0.34, 0.32, 0.48, segs=18, rot_xyz=(1.42, 0.15, 0.55), cyl_uv=True)
        for center, rad, seed in [
            ((0.82, -0.42, 0.18), (0.32, 0.24, 0.19), 51),
            ((-0.82, 0.44, 0.16), (0.28, 0.22, 0.17), 53),
            ((0.46, 0.58, 0.14), (0.25, 0.20, 0.15), 59),
            ((-0.68, -0.52, 0.15), (0.26, 0.21, 0.16), 61),
        ]:
            add_sculpted_rock(bm_marble, center, rad, subdiv=2, seed=seed, flatten_bottom=True)
        add_sculpted_rock(bm_scorch, (0.62, -0.30, 0.28), (0.26, 0.22, 0.15), subdiv=2, seed=67, flatten_bottom=True)

        # Pastoral moss pillows nestled on stepped plinth ledges
        for mp, mr, ms in [
            ((-0.66, -0.36, 0.33), (0.30, 0.22, 0.08), 71),
            ((0.52, 0.38, 0.32), (0.28, 0.24, 0.09), 73),
            ((-0.44, 0.48, 0.59), (0.26, 0.20, 0.07), 79),
            ((0.42, -0.46, 0.58), (0.24, 0.18, 0.07), 83),
        ]:
            add_sculpted_rock(bm_moss, mp, mr, subdiv=2, seed=ms, flatten_bottom=True)

        # Curved double-sided MASK fern/ivy cards sprouting around the damp stone plinth
        for idx in range(14):
            ang = (idx / 14.0) * math.tau + 0.18 * (idx % 3)
            rad = 0.72 + 0.16 * (idx % 2)
            ox = math.cos(ang) * rad
            oy = math.sin(ang) * rad
            oz = 0.14 + 0.22 * (idx % 3 == 0)
            d_vec = Vector((math.cos(ang), math.sin(ang), 0.35 + 0.15 * (idx % 2))).normalized()
            add_curved_foliage_card(
                bm_fronds, Vector((ox, oy, oz)), d_vec, Vector((0, 0, 1)),
                length=0.52 + 0.16 * (idx % 3), width=0.34 + 0.08 * (idx % 2),
                arch_up=0.22, droop_tip=0.28, camber=0.14, roll_deg=(idx % 3 - 1) * 18.0,
            )

        return [
            make_mesh_obj("dan_colonnade_marble", bm_marble, mat_marble, smooth=True),
            make_mesh_obj("dan_colonnade_scorch", bm_scorch, mat_scorch, smooth=False, recalc=False),
            make_mesh_obj("dan_colonnade_bronze", bm_bronze, mat_bronze, smooth=True),
            make_mesh_obj("dan_colonnade_moss", bm_moss, mat_moss, smooth=True),
            make_mesh_obj("dan_colonnade_fronds", bm_fronds, mat_fronds, smooth=True, recalc=False),
        ]

    # ========================================================================
    # PROP 2: pr_dan_khoonda_relay.glb
    # ========================================================================
    def build_dan_khoonda_relay(tmp_dir: Path) -> list[bpy.types.Object]:
        S = 512
        yy, xx = np.mgrid[0:S, 0:S].astype(np.float32) / S
        n1 = fbm(S, S, 201, 5)
        n2 = fbm(S, S, 211, 4)
        br = brushed_noise(S, S, 223, horiz=True)

        seams = np.maximum(
            (np.abs((xx * 2.0) % 1.0 - 0.5) > 0.488).astype(np.float32),
            (np.abs((yy * 2.0) % 1.0 - 0.5) > 0.488).astype(np.float32),
        )
        chip = np.clip((n1 - 0.66) * 4.2, 0.0, 1.0) * (1.0 - seams)
        dirt = np.clip((n2 - 0.46) * 2.2, 0.0, 1.0)

        # Khoonda Militia olive-drab painted durasteel
        ol_rgb = np.stack([
            (0.26 + 0.08 * br - 0.08 * seams + 0.08 * dirt) * (1.0 - chip) + 0.52 * chip,
            (0.31 + 0.08 * br - 0.08 * seams + 0.05 * dirt) * (1.0 - chip) + 0.53 * chip,
            (0.22 + 0.06 * br - 0.07 * seams + 0.02 * dirt) * (1.0 - chip) + 0.55 * chip,
        ], axis=-1)
        ol_orm = np.stack([
            np.clip(0.94 - 0.44 * seams - 0.14 * dirt, 0.38, 1.0),
            np.clip(0.54 + 0.22 * dirt - 0.26 * chip, 0.22, 0.90),
            np.clip(0.28 + 0.58 * chip - 0.12 * dirt, 0.06, 0.92),
        ], axis=-1)
        mat_olive = make_pbr_mat("dan_khoonda_olive", tmp_dir, np.clip(ol_rgb, 0, 1), height_to_normal(0.56 + 0.1 * br - 0.4 * seams, 2.6), ol_orm)

        # Canon Aurebesh KHOONDA militia identification plaque (ZERO English letters!)
        v_up = 1.0 - yy
        bdr = ((xx < 0.045) | (xx > 0.955) | (v_up < 0.07) | (v_up > 0.93)).astype(np.float32)
        stripe = ((v_up > 0.14) & (v_up < 0.24) & (xx > 0.08) & (xx < 0.92)).astype(np.float32)
        aur_main = render_aurebesh_text(S, S, "KHOONDA", 0.08, 0.92, 0.46, 0.78, stroke=0.011)
        aur_sub = render_aurebesh_text(S, S, "SEC NET", 0.16, 0.84, 0.27, 0.41, stroke=0.008)
        ink = np.clip(aur_main + aur_sub * 0.82, 0.0, 1.0)
        pl_rgb = np.stack([
            0.20 + 0.06 * br + 0.48 * stripe * (1.0 - 0.3 * n2) + 0.58 * ink + 0.16 * bdr,
            0.24 + 0.06 * br + 0.38 * stripe * (1.0 - 0.3 * n2) + 0.52 * ink + 0.17 * bdr,
            0.22 + 0.05 * br + 0.14 * stripe * (1.0 - 0.3 * n2) + 0.36 * ink + 0.18 * bdr,
        ], axis=-1)
        pl_orm = np.stack([
            np.clip(0.92 - 0.22 * bdr, 0.50, 1.0),
            np.clip(0.46 + 0.18 * (1.0 - br) - 0.14 * ink, 0.22, 0.82),
            np.clip(0.42 + 0.30 * bdr - 0.20 * ink, 0.12, 0.84),
        ], axis=-1)
        mat_plaque = make_pbr_mat(
            "dan_khoonda_plaque", tmp_dir, np.clip(pl_rgb, 0, 1),
            height_to_normal(0.5 + 0.12 * bdr + 0.08 * ink, 2.0), pl_orm,
        )

        # Dark structural gunmetal steel
        S2 = 256
        nd = fbm(S2, S2, 229, 4)
        bd = brushed_noise(S2, S2, 233, horiz=True)
        st_rgb = np.stack([0.19 + 0.08 * bd + 0.04 * nd, 0.21 + 0.08 * bd + 0.04 * nd, 0.23 + 0.09 * bd + 0.04 * nd], axis=-1)
        st_orm = np.stack([np.clip(0.88 + 0.12 * nd, 0.50, 1.0), np.clip(0.38 + 0.20 * (1.0 - bd), 0.20, 0.78), np.full((S2, S2), 0.80, dtype=np.float32)], axis=-1)
        mat_steel = make_pbr_mat("dan_relay_chassis", tmp_dir, np.clip(st_rgb, 0, 1), height_to_normal(0.5 + 0.15 * bd, 2.0), st_orm)

        # Off-white weathered ceramic-alloy parabolic dish
        y2, x2 = np.mgrid[0:S2, 0:S2].astype(np.float32) / S2
        ribs = (np.abs(np.sin(y2 * math.tau * 6.0)) > 0.94).astype(np.float32)
        ds_rgb = np.stack([0.66 + 0.08 * bd - 0.10 * nd - 0.08 * ribs, 0.64 + 0.08 * bd - 0.09 * nd - 0.08 * ribs, 0.58 + 0.07 * bd - 0.08 * nd - 0.07 * ribs], axis=-1)
        ds_orm = np.stack([np.clip(0.92 - 0.24 * ribs, 0.48, 1.0), np.clip(0.46 + 0.22 * nd, 0.28, 0.82), np.full((S2, S2), 0.24, dtype=np.float32)], axis=-1)
        mat_dish = make_pbr_mat("dan_relay_dish", tmp_dir, np.clip(ds_rgb, 0, 1), height_to_normal(0.52 + 0.18 * ribs + 0.08 * nd, 2.2), ds_orm)

        # Tarnished brass hardware
        br_rgb = np.stack([0.66 + 0.14 * bd, 0.50 + 0.10 * bd, 0.24 + 0.06 * bd], axis=-1)
        br_orm = np.stack([np.full((S2, S2), 0.90, dtype=np.float32), np.clip(0.28 + 0.20 * (1.0 - bd), 0.16, 0.56), np.full((S2, S2), 0.88, dtype=np.float32)], axis=-1)
        mat_brass = make_pbr_mat("dan_relay_brass", tmp_dir, np.clip(br_rgb, 0, 1), height_to_normal(0.5 + 0.14 * bd, 1.6), br_orm)

        # Bloom-safe amber-gold perimeter beacon (emissiveFactor <= 0.70!)
        em_arr = np.broadcast_to(np.array([0.96, 0.64, 0.20], dtype=np.float32), (32, 32, 3)).copy()
        mat_beacon = make_pbr_mat(
            "dan_relay_beacon", tmp_dir, em_arr, emissive=em_arr,
            emissive_strength=0.70, metallic=0.10, roughness=0.26,
            extras={"pulse_hz": 0.55, "emissive_boost": 0.70},
        )

        bm_olive, bm_plaque, bm_steel, bm_dish, bm_brass, bm_beacon = (bmesh.new() for _ in range(6))

        # Grounded heavy octagonal anchor base + 3 splayed outrigger legs (angled clear of front -Y plaque!)
        add_octa_prism(bm_steel, (0.0, 0.0, 0.12), (1.08, 1.08), 0.24, chamfer=0.35, bevel=0.02)
        for k in range(3):
            a = k * (math.tau / 3.0) + math.radians(-30.0)
            px, py = math.cos(a) * 0.72, math.sin(a) * 0.72
            add_tube_between(bm_steel, (math.cos(a) * 0.34, math.sin(a) * 0.34, 0.72), (px, py, 0.08), 0.055, segs=10)
            add_octa_prism(bm_steel, (px, py, 0.045), (0.28, 0.28), 0.09, chamfer=0.30, bevel=0.012)
            add_cylinder(bm_brass, (px, py, 0.11), 0.04, 0.04, 0.05, segs=8)

        # Central armored field telemetry cabinet (Z=0.24..1.66)
        add_octa_prism(bm_olive, (0.0, 0.0, 0.95), (0.86, 0.78), 1.42, chamfer=0.22, bevel=0.022)
        add_octa_prism(bm_steel, (0.0, 0.0, 1.69), (0.92, 0.84), 0.10, chamfer=0.22, bevel=0.015)
        add_octa_prism(bm_steel, (0.0, 0.0, 0.27), (0.94, 0.86), 0.08, chamfer=0.22, bevel=0.012)

        # Recessed side cooling louvers + maintenance clasps + power conduits
        add_louver_vent(bm_steel, bm_olive, (0.44, 0.0, 0.92), 0.44, 0.56, depth=0.032, n_slats=6, rot_xyz=(0.0, 0.0, math.pi * 0.5))
        add_louver_vent(bm_steel, bm_olive, (-0.44, 0.0, 0.92), 0.44, 0.56, depth=0.032, n_slats=6, rot_xyz=(0.0, 0.0, -math.pi * 0.5))
        add_clasp_latch(bm_steel, bm_brass, (-0.24, -0.40, 0.62), w=0.08, h=0.13)
        add_clasp_latch(bm_steel, bm_brass, (0.24, -0.40, 0.62), w=0.08, h=0.13)
        add_pipe_curve(bm_steel, [(0.34, -0.34, 1.50), (0.48, -0.42, 1.15), (0.48, -0.42, 0.40), (0.34, -0.34, 0.20)], 0.026, segs=10)
        add_pipe_curve(bm_steel, [(-0.34, 0.34, 1.50), (-0.48, 0.42, 1.15), (-0.48, 0.42, 0.40), (-0.34, 0.34, 0.20)], 0.026, segs=10)

        # Front (-Y) and Rear (+Y) Aurebesh KHOONDA identification plates framed in beveled steel
        add_beveled_box(bm_steel, (0.0, -0.398, 1.18), (0.64, 0.032, 0.34), bevel=0.008)
        add_quad_panel(bm_plaque, (0.0, -0.416, 1.18), 0.58, 0.28, rot_xyz=(0.0, 0.0, 0.0))
        add_beveled_box(bm_steel, (0.0, 0.398, 1.18), (0.64, 0.032, 0.34), bevel=0.008)
        add_quad_panel(bm_plaque, (0.0, 0.416, 1.18), 0.58, 0.28, rot_xyz=(0.0, 0.0, math.pi))

        # Open 3-pole lattice tubular antenna mast (Z=1.70..3.60) with horizontal & diagonal bracing!
        mast_r0, mast_r1 = 0.25, 0.14
        poles_bot, poles_top = [], []
        for k in range(3):
            a = k * (math.tau / 3.0) + math.radians(90.0)
            p0 = (math.cos(a) * mast_r0, math.sin(a) * mast_r0, 1.70)
            p1 = (math.cos(a) * mast_r1, math.sin(a) * mast_r1, 3.60)
            poles_bot.append(p0)
            poles_top.append(p1)
            add_tube_between(bm_steel, p0, p1, 0.030, segs=10, r1=0.024)
        for level in (0.25, 0.55, 0.85, 1.0):
            pts = [
                (
                    poles_bot[k][0] + (poles_top[k][0] - poles_bot[k][0]) * level,
                    poles_bot[k][1] + (poles_top[k][1] - poles_bot[k][1]) * level,
                    1.70 + 1.90 * level,
                )
                for k in range(3)
            ]
            for k in range(3):
                add_tube_between(bm_steel, pts[k], pts[(k + 1) % 3], 0.018, segs=8)
        # Diagonal cross-braces for unmistakable lattice tower silhouette
        for seg_idx in range(3):
            t0, t1 = seg_idx * 0.30, (seg_idx + 1) * 0.30
            for k in range(3):
                kn = (k + 1) % 3
                a0 = tuple(poles_bot[k][j] + (poles_top[k][j] - poles_bot[k][j]) * t0 for j in range(3))
                b1 = tuple(poles_bot[kn][j] + (poles_top[kn][j] - poles_bot[kn][j]) * t1 for j in range(3))
                add_tube_between(bm_steel, a0, b1, 0.014, segs=6)

        # Sculpted parabolic perimeter scanner dish mounted on mast at Z=3.05 aiming forward-upward (-Y)
        dish_center = (0.0, -0.26, 3.05)
        dish_rot = (math.radians(74.0), 0.0, 0.0)
        dish_prof = [
            (0.06, -0.10), (0.24, -0.06), (0.44, 0.02), (0.56, 0.14),
            (0.58, 0.18), (0.54, 0.19), (0.41, 0.07), (0.20, 0.00), (0.04, -0.02),
        ]
        add_lathe(bm_dish, dish_prof, segs=24, center=dish_center, rot_xyz=dish_rot, cap_bottom=True, cap_top=False)
        add_beveled_box(bm_steel, (0.0, -0.10, 3.05), (0.22, 0.28, 0.20), bevel=0.015)
        # Dish feed-horn + 3 receiver tripod struts
        m_dish = Matrix.Translation(Vector(dish_center)) @ Euler(dish_rot, "XYZ").to_matrix().to_4x4()
        horn_tip = m_dish @ Vector((0.0, 0.0, 0.44))
        horn_base = m_dish @ Vector((0.0, 0.0, 0.02))
        add_tube_between(bm_brass, tuple(horn_base), tuple(horn_tip), 0.022, segs=10, r1=0.036)
        for k in range(3):
            a = k * (math.tau / 3.0)
            rim_p = m_dish @ Vector((0.50 * math.cos(a), 0.50 * math.sin(a), 0.15))
            add_tube_between(bm_steel, tuple(rim_p), tuple(horn_tip), 0.011, segs=6)

        # Lateral telemetry dipole aerials + caged crown perimeter beacon (Z=3.60..3.94)
        add_tube_between(bm_steel, (-0.42, 0.06, 3.42), (0.42, 0.06, 3.42), 0.016, segs=8)
        for sx in (-0.40, 0.40):
            add_tube_between(bm_brass, (sx, 0.06, 3.22), (sx, 0.06, 3.82), 0.011, segs=8, r1=0.005)
        add_cylinder(bm_steel, (0.0, 0.0, 3.63), 0.16, 0.14, 0.08, segs=16)
        add_cylinder(bm_beacon, (0.0, 0.0, 3.77), 0.075, 0.075, 0.18, segs=16, cyl_uv=True)
        add_cylinder(bm_steel, (0.0, 0.0, 3.90), 0.12, 0.04, 0.08, segs=16)
        # 4 protective steel cage bars around the recessed beacon glass
        for k in range(4):
            a = k * math.pi * 0.5 + math.pi * 0.25
            add_tube_between(
                bm_steel,
                (0.11 * math.cos(a), 0.11 * math.sin(a), 3.66),
                (0.10 * math.cos(a), 0.10 * math.sin(a), 3.88),
                0.012, segs=6,
            )

        return [
            make_mesh_obj("dan_relay_olive", bm_olive, mat_olive, smooth=False),
            make_mesh_obj("dan_relay_plaque", bm_plaque, mat_plaque, smooth=False, recalc=False),
            make_mesh_obj("dan_relay_steel", bm_steel, mat_steel, smooth=True),
            make_mesh_obj("dan_relay_dish", bm_dish, mat_dish, smooth=True),
            make_mesh_obj("dan_relay_brass", bm_brass, mat_brass, smooth=True),
            make_mesh_obj("dan_relay_beacon", bm_beacon, mat_beacon, smooth=True),
        ]

    # ========================================================================
    # PROP 3: pr_dan_field_shrine.glb
    # ========================================================================
    def build_dan_field_shrine(tmp_dir: Path) -> list[bpy.types.Object]:
        S = 512
        yy, xx = np.mgrid[0:S, 0:S].astype(np.float32) / S
        n1 = fbm(S, S, 307, 5)
        n2 = fbm(S, S, 313, 4)
        lichen = np.clip((n2 - 0.58) * 3.5, 0.0, 1.0)
        border = ((np.abs(xx - 0.5) > 0.42) | (np.abs((yy * 3.0) % 1.0 - 0.5) > 0.46)).astype(np.float32)
        h_st = np.clip(0.55 + 0.18 * n1 - 0.24 * border + 0.08 * lichen, 0.0, 1.0)
        st_rgb = np.stack([
            0.54 + 0.12 * n1 - 0.09 * border - 0.10 * lichen,
            0.52 + 0.11 * n1 - 0.08 * border + 0.06 * lichen,
            0.42 + 0.09 * n1 - 0.07 * border - 0.12 * lichen,
        ], axis=-1)
        st_orm = np.stack([
            np.clip(0.92 - 0.34 * border - 0.12 * (1.0 - n1), 0.40, 1.0),
            np.clip(0.72 + 0.18 * (1.0 - n1) + 0.08 * lichen, 0.56, 0.95),
            np.zeros((S, S), dtype=np.float32),
        ], axis=-1)
        mat_stone = make_pbr_mat("dan_pastoral_stone", tmp_dir, np.clip(st_rgb, 0, 1), height_to_normal(h_st, 3.0), st_orm)

        S2 = 256
        nb = fbm(S2, S2, 331, 4)
        bb = brushed_noise(S2, S2, 337, horiz=True)
        br_rgb = np.stack([0.58 + 0.12 * bb - 0.12 * (1.0 - nb), 0.46 + 0.10 * bb - 0.06 * (1.0 - nb), 0.26 + 0.06 * bb], axis=-1)
        br_orm = np.stack([np.clip(0.86 + 0.12 * nb, 0.50, 1.0), np.clip(0.34 + 0.22 * (1.0 - bb), 0.20, 0.62), np.full((S2, S2), 0.84, dtype=np.float32)], axis=-1)
        mat_bronze = make_pbr_mat("dan_shrine_bronze", tmp_dir, np.clip(br_rgb, 0, 1), height_to_normal(0.5 + 0.16 * bb, 1.8), br_orm)

        nm = fbm(S2, S2, 347, 5)
        ms_rgb = np.stack([0.19 + 0.09 * nm, 0.30 + 0.12 * nm, 0.11 + 0.05 * nm], axis=-1)
        ms_orm = np.stack([np.clip(0.84 + 0.14 * nm, 0.48, 1.0), np.clip(0.84 + 0.12 * (1.0 - nm), 0.72, 0.96), np.zeros((S2, S2), dtype=np.float32)], axis=-1)
        mat_moss = make_pbr_mat("dan_shrine_moss", tmp_dir, np.clip(ms_rgb, 0, 1), height_to_normal(nm, 2.8), ms_orm)

        f_rgba, f_nrm, f_orm = build_fern_card_textures()
        mat_fronds = make_pbr_mat(
            "dan_shrine_foliage", tmp_dir, f_rgba, f_nrm, f_orm,
            alpha_mode="MASK", alpha_cutoff=0.45, double_sided=True,
        )

        bm_stone, bm_bronze, bm_moss, bm_fronds = (bmesh.new() for _ in range(4))

        # Two-step rough-hewn pastoral limestone dais
        add_octa_prism(bm_stone, (0.0, 0.0, 0.12), (1.30, 1.16), 0.24, chamfer=0.34, bevel=0.025)
        add_octa_prism(bm_stone, (0.0, 0.0, 0.32), (0.94, 0.82), 0.18, chamfer=0.30, bevel=0.020)

        # Tapered carved Jedi boundary waystone stele (Z=0.38..2.32) with notched temple shoulders
        add_tapered_prism_4(bm_stone, 0.38, 1.66, (0.72, 0.44), (0.58, 0.36), chamfer=0.20)
        add_tapered_prism_4(bm_stone, 1.66, 2.08, (0.52, 0.33), (0.38, 0.25), chamfer=0.22)
        add_tapered_prism_4(bm_stone, 2.08, 2.34, (0.38, 0.25), (0.08, 0.08), chamfer=0.25)
        # Side architectural framing ribs
        for sx in (-0.34, 0.34):
            add_beveled_box(bm_stone, (sx, 0.0, 1.02), (0.09, 0.26, 1.16), bevel=0.015)

        # Ancient Jedi bronze balance compass medallions & vertical inlay bars (front -Y and rear +Y)
        for sy in (-0.21, 0.21):
            add_torus_ring(bm_bronze, (0.0, sy, 1.38), 0.145, 0.024, major_segs=24, minor_segs=8, rot_xyz=(math.pi * 0.5, 0.0, 0.0))
            add_beveled_box(bm_bronze, (0.0, sy, 1.38), (0.055, 0.036, 0.42), bevel=0.008)
            add_beveled_box(bm_bronze, (0.0, sy, 1.38), (0.32, 0.036, 0.045), bevel=0.008)
            add_beveled_box(bm_bronze, (0.0, sy, 0.84), (0.042, 0.030, 0.42), bevel=0.006)
        add_torus_ring(bm_bronze, (0.0, 0.0, 1.67), 0.28, 0.026, major_segs=24, minor_segs=8)

        # Mossy field cairn boulders around base + moss cushions over shoulder & steps
        for rp, rr, rs in [
            ((0.58, -0.32, 0.14), (0.24, 0.20, 0.16), 353),
            ((-0.56, 0.34, 0.15), (0.26, 0.21, 0.17), 359),
            ((-0.48, -0.42, 0.11), (0.20, 0.17, 0.13), 367),
            ((0.44, 0.44, 0.12), (0.22, 0.18, 0.14), 373),
        ]:
            add_sculpted_rock(bm_stone, rp, rr, subdiv=2, seed=rs, flatten_bottom=True)
        for mp, mr, ms in [
            ((0.26, 0.10, 1.68), (0.18, 0.16, 0.06), 379),
            ((-0.38, -0.26, 0.26), (0.26, 0.20, 0.07), 383),
            ((0.36, 0.24, 0.26), (0.24, 0.18, 0.07), 389),
        ]:
            add_sculpted_rock(bm_moss, mp, mr, subdiv=2, seed=ms, flatten_bottom=True)

        # Lush overgrown meadow fern fronds fanning around the base and trailing off the right shoulder
        for idx in range(16):
            ang = (idx / 16.0) * math.tau + 0.15 * (idx % 3)
            rad = 0.46 + 0.14 * (idx % 2)
            ox, oy = math.cos(ang) * rad, math.sin(ang) * rad
            oz = 0.12 + 0.16 * (idx % 3 == 0)
            d_vec = Vector((math.cos(ang), math.sin(ang), 0.38 + 0.18 * (idx % 2))).normalized()
            add_curved_foliage_card(
                bm_fronds, Vector((ox, oy, oz)), d_vec, Vector((0, 0, 1)),
                length=0.46 + 0.14 * (idx % 3), width=0.30 + 0.08 * (idx % 2),
                arch_up=0.24, droop_tip=0.30, camber=0.14, roll_deg=(idx % 3 - 1) * 20.0,
            )
        for k in range(4):
            a = -0.5 + k * 0.45
            d_vec = Vector((math.cos(a), math.sin(a), -0.18)).normalized()
            add_curved_foliage_card(
                bm_fronds, Vector((0.22, 0.08 * (k - 1.5), 1.66)), d_vec, Vector((0, 0, 1)),
                length=0.42, width=0.26, arch_up=0.16, droop_tip=0.42, camber=0.12,
            )

        return [
            make_mesh_obj("dan_shrine_stone", bm_stone, mat_stone, smooth=False),
            make_mesh_obj("dan_shrine_bronze", bm_bronze, mat_bronze, smooth=True),
            make_mesh_obj("dan_shrine_moss", bm_moss, mat_moss, smooth=True),
            make_mesh_obj("dan_shrine_fronds", bm_fronds, mat_fronds, smooth=True, recalc=False),
        ]

    # ========================================================================
    # PROP 4: pr_kor_sith_obelisk.glb
    # ========================================================================
    def build_kor_sith_obelisk(tmp_dir: Path) -> list[bpy.types.Object]:
        S = 512
        yy, xx = np.mgrid[0:S, 0:S].astype(np.float32) / S
        n1 = fbm(S, S, 503, 5)
        n2 = fbm(S, S, 509, 4)
        cracks = np.clip(1.0 - np.abs(np.sin((xx * 6.0 - yy * 4.5 + n1 * 2.8) * math.pi)) / 0.12, 0.0, 1.0)
        sand_dust = np.clip((n2 - 0.50) * 2.3, 0.0, 1.0) * 0.48 + cracks * 0.36
        h_ob = np.clip(0.58 + 0.16 * n1 - 0.42 * cracks, 0.0, 1.0)
        # Cracked red-black Korriban obsidian-basalt with crimson canyon dust trapped in fissures
        ob_rgb = np.stack([
            0.17 + 0.08 * n1 + 0.24 * sand_dust - 0.05 * cracks,
            0.12 + 0.06 * n1 + 0.12 * sand_dust - 0.04 * cracks,
            0.11 + 0.06 * n1 + 0.08 * sand_dust - 0.04 * cracks,
        ], axis=-1)
        ob_orm = np.stack([
            np.clip(0.92 - 0.48 * cracks - 0.14 * (1.0 - n1), 0.30, 1.0),
            np.clip(0.38 + 0.42 * sand_dust + 0.14 * (1.0 - n1), 0.26, 0.94),
            np.clip(0.14 * (1.0 - sand_dust), 0.0, 0.20),
        ], axis=-1)
        mat_obsidian = make_pbr_mat("kor_red_obsidian", tmp_dir, np.clip(ob_rgb, 0, 1), height_to_normal(h_ob, 3.4), ob_orm)

        # Wind-scoured Korriban crimson sandstone base
        S2 = 256
        ns = fbm(S2, S2, 521, 5)
        y2, _ = np.mgrid[0:S2, 0:S2].astype(np.float32) / S2
        strata = np.sin(y2 * math.tau * 9.0 + ns * 2.4) * 0.5 + 0.5
        sd_rgb = np.stack([0.38 + 0.12 * ns + 0.06 * strata, 0.19 + 0.07 * ns + 0.03 * strata, 0.13 + 0.05 * ns], axis=-1)
        sd_orm = np.stack([np.clip(0.86 + 0.12 * ns, 0.48, 1.0), np.clip(0.78 + 0.14 * (1.0 - ns), 0.64, 0.96), np.zeros((S2, S2), dtype=np.float32)], axis=-1)
        mat_sand = make_pbr_mat("kor_sand_base", tmp_dir, np.clip(sd_rgb, 0, 1), height_to_normal(0.5 + 0.2 * strata + 0.15 * ns, 3.0), sd_orm)

        # Oxidized ancient Sith bronze collars & blade brackets
        bb = brushed_noise(S2, S2, 541, horiz=True)
        br_rgb = np.stack([0.48 + 0.14 * bb, 0.34 + 0.10 * bb, 0.17 + 0.05 * bb], axis=-1)
        br_orm = np.stack([np.clip(0.84 + 0.14 * ns, 0.48, 1.0), np.clip(0.32 + 0.22 * (1.0 - bb), 0.18, 0.62), np.full((S2, S2), 0.86, dtype=np.float32)], axis=-1)
        mat_bronze = make_pbr_mat("kor_sith_bronze", tmp_dir, np.clip(br_rgb, 0, 1), height_to_normal(0.5 + 0.16 * bb, 2.0), br_orm)

        # Recessed ancient Sith geometric rune channels (emissiveFactor <= 0.70, bloom-safe!)
        runes = render_sith_runes_atlas(S, S)
        rn_alb = np.stack([
            0.12 + 0.68 * runes,
            0.08 + 0.34 * runes,
            0.07 + 0.09 * runes,
        ], axis=-1)
        rn_em = np.stack([
            0.98 * runes,
            0.48 * runes,
            0.12 * runes,
        ], axis=-1)
        rn_orm = np.stack([
            np.clip(0.88 - 0.35 * runes, 0.40, 1.0),
            np.clip(0.76 - 0.36 * runes, 0.32, 0.92),
            np.full((S, S), 0.12, dtype=np.float32),
        ], axis=-1)
        mat_runes = make_pbr_mat(
            "kor_ember_runes", tmp_dir, np.clip(rn_alb, 0, 1),
            height_to_normal(0.65 - 0.45 * runes, 3.0), rn_orm,
            emissive=np.clip(rn_em, 0, 1.0), emissive_strength=0.70,
            extras={"pulse_hz": 0.38, "emissive_boost": 0.70},
        )

        bm_obs, bm_sand, bm_bronze, bm_runes = (bmesh.new() for _ in range(4))

        # Brutalist 2-tier sloped sandstone & obsidian pedestal
        add_tapered_prism_4(bm_sand, 0.00, 0.38, (1.60, 1.60), (1.36, 1.36), chamfer=0.22)
        add_tapered_prism_4(bm_obs, 0.38, 0.88, (1.28, 1.28), (1.02, 1.02), chamfer=0.20)

        # 4 razor-angled brutalist buttress fins flanking the base
        for k in range(4):
            a = k * math.pi * 0.5 + math.pi * 0.25
            ca, sa = math.cos(a), math.sin(a)
            pts = [
                (ca * 0.44, sa * 0.44, 1.56),
                (ca * 0.76, sa * 0.76, 0.82),
                (ca * 0.80, sa * 0.80, 0.18),
            ]
            add_swept_polyline(bm_obs, pts, wx=0.18, wy=0.26, up_hint=(-sa, ca, 0.0))
            add_beveled_box(bm_bronze, (ca * 0.62, sa * 0.62, 1.05), (0.24, 0.24, 0.10), bevel=0.014, rot_xyz=(0.0, 0.0, a))

        # Towering monolithic obelisk shaft split by stepped tectonic cleft + bronze collars
        add_tapered_prism_4(bm_obs, 0.86, 2.38, (0.94, 0.94), (0.76, 0.76), chamfer=0.18)
        add_tapered_prism_4(bm_obs, 2.48, 3.84, (0.74, 0.74), (0.56, 0.56), chamfer=0.18)
        # Stepped tectonic fracture waist between lower and upper monolith segments
        add_tapered_prism_4(bm_obs, 2.36, 2.50, (0.72, 0.72), (0.68, 0.68), chamfer=0.22)
        # Pyramidal apex spire (Z=3.84..4.40)
        add_tapered_prism_4(bm_obs, 3.84, 4.40, (0.56, 0.56), (0.04, 0.04), chamfer=0.18)

        # Tarnished Sith bronze structural binding bands & corner claw flanges
        for zb, wb in [(1.58, 0.92), (2.43, 0.84), (3.32, 0.70)]:
            add_tapered_prism_4(bm_bronze, zb - 0.06, zb + 0.06, (wb, wb), (wb * 0.98, wb * 0.98), chamfer=0.20)

        # Recessed ancient Sith rune steles inset on all 4 faces, framed by dark obsidian stone ribs!
        for k in range(4):
            a = k * math.pi * 0.5
            m_face = Euler((0.0, 0.0, a), "XYZ").to_matrix()
            # Lower rune recess (Z=1.02..2.24)
            p_low = m_face @ Vector((0.0, -0.435, 1.66))
            add_quad_panel(bm_runes, tuple(p_low), 0.24, 1.18, rot_xyz=(0.0, 0.0, a))
            for sx in (-0.145, 0.145):
                p_rib = m_face @ Vector((sx, -0.452, 1.66))
                add_beveled_box(bm_obs, tuple(p_rib), (0.065, 0.055, 1.24), bevel=0.01, rot_xyz=(0.0, 0.0, a))
            # Upper rune recess (Z=2.62..3.68)
            p_hi = m_face @ Vector((0.0, -0.340, 3.16))
            add_quad_panel(bm_runes, tuple(p_hi), 0.19, 0.98, rot_xyz=(0.0, 0.0, a))
            for sx in (-0.120, 0.120):
                p_rib = m_face @ Vector((sx, -0.356, 3.16))
                add_beveled_box(bm_obs, tuple(p_rib), (0.055, 0.050, 1.04), bevel=0.01, rot_xyz=(0.0, 0.0, a))

        # Angular cleaved obsidian shards scattered around base
        for sp, sr, ss in [
            ((0.76, -0.52, 0.16), (0.24, 0.16, 0.18), 557),
            ((-0.74, 0.48, 0.14), (0.22, 0.18, 0.16), 563),
            ((0.52, 0.72, 0.13), (0.20, 0.15, 0.15), 569),
            ((-0.62, -0.68, 0.15), (0.21, 0.17, 0.17), 571),
        ]:
            add_sculpted_rock(bm_obs, sp, sr, subdiv=1, seed=ss, flatten_bottom=True)

        return [
            make_mesh_obj("kor_obelisk_obsidian", bm_obs, mat_obsidian, smooth=False),
            make_mesh_obj("kor_obelisk_sandstone", bm_sand, mat_sand, smooth=False),
            make_mesh_obj("kor_obelisk_bronze", bm_bronze, mat_bronze, smooth=True),
            make_mesh_obj("kor_obelisk_runes", bm_runes, mat_runes, smooth=False, recalc=False),
        ]

    # ========================================================================
    # PROP 5: pr_kor_tomb_brazier.glb
    # ========================================================================
    def build_kor_tomb_brazier(tmp_dir: Path) -> list[bpy.types.Object]:
        S = 512
        yy, xx = np.mgrid[0:S, 0:S].astype(np.float32) / S
        n1 = fbm(S, S, 601, 5)
        n2 = fbm(S, S, 607, 4)

        # Carved Korriban funeral red-brown sandstone sarcophagus plinth
        chev = (np.abs(((xx * 4.0 + np.abs(yy * 4.0 - 2.0)) % 1.0) - 0.5) < 0.05).astype(np.float32)
        h_s = np.clip(0.55 + 0.16 * n1 - 0.34 * chev, 0.0, 1.0)
        st_rgb = np.stack([
            0.34 + 0.11 * n1 - 0.09 * chev + 0.08 * n2,
            0.18 + 0.06 * n1 - 0.06 * chev + 0.04 * n2,
            0.13 + 0.04 * n1 - 0.04 * chev + 0.02 * n2,
        ], axis=-1)
        st_orm = np.stack([
            np.clip(0.90 - 0.40 * chev, 0.36, 1.0),
            np.clip(0.76 + 0.16 * (1.0 - n1), 0.60, 0.96),
            np.zeros((S, S), dtype=np.float32),
        ], axis=-1)
        mat_stone = make_pbr_mat("kor_sarcophagus_stone", tmp_dir, np.clip(st_rgb, 0, 1), height_to_normal(h_s, 3.2), st_orm)

        # Hammered verdigris-corroded bronze ritual fire-bowl
        br = brushed_noise(S, S, 613, horiz=True)
        verdigris = np.clip((n2 - 0.52) * 3.0, 0.0, 1.0)
        hammer = np.sin(xx * math.tau * 16.0) * np.sin(yy * math.tau * 16.0) * 0.08
        bz_rgb = np.stack([
            (0.46 + 0.14 * br) * (1.0 - verdigris) + 0.18 * verdigris,
            (0.32 + 0.10 * br) * (1.0 - verdigris) + 0.38 * verdigris,
            (0.16 + 0.05 * br) * (1.0 - verdigris) + 0.30 * verdigris,
        ], axis=-1)
        bz_orm = np.stack([
            np.clip(0.88 - 0.22 * verdigris, 0.46, 1.0),
            np.clip(0.34 + 0.46 * verdigris + 0.12 * (1.0 - br), 0.22, 0.90),
            np.clip(0.84 * (1.0 - verdigris) + 0.12 * verdigris, 0.10, 0.92),
        ], axis=-1)
        mat_bronze = make_pbr_mat("kor_corroded_bronze", tmp_dir, np.clip(bz_rgb, 0, 1), height_to_normal(0.5 + hammer + 0.14 * n1, 2.4), bz_orm)

        # Soot-blackened forged iron brackets & spikes
        S2 = 256
        ni = fbm(S2, S2, 619, 4)
        ir_rgb = np.stack([0.11 + 0.05 * ni, 0.105 + 0.05 * ni, 0.11 + 0.05 * ni], axis=-1)
        ir_orm = np.stack([np.clip(0.84 + 0.14 * ni, 0.48, 1.0), np.clip(0.46 + 0.24 * (1.0 - ni), 0.28, 0.84), np.full((S2, S2), 0.82, dtype=np.float32)], axis=-1)
        mat_iron = make_pbr_mat("kor_forged_iron", tmp_dir, np.clip(ir_rgb, 0, 1), height_to_normal(0.5 + 0.18 * ni, 2.4), ir_orm)

        # Charred volcanic coal & grey funeral ash
        nc = fbm(S2, S2, 631, 5)
        ash = np.clip((nc - 0.62) * 3.0, 0.0, 1.0)
        co_rgb = np.stack([0.07 + 0.26 * ash, 0.065 + 0.23 * ash, 0.065 + 0.21 * ash], axis=-1)
        co_orm = np.stack([np.clip(0.78 + 0.18 * ash, 0.42, 1.0), np.full((S2, S2), 0.92, dtype=np.float32), np.zeros((S2, S2), dtype=np.float32)], axis=-1)
        mat_coal = make_pbr_mat("kor_charred_coal", tmp_dir, np.clip(co_rgb, 0, 1), height_to_normal(nc, 3.8), co_orm)

        # Deeply recessed smoldering molten crimson-amber coal bed (emissiveFactor <= 0.70 bloom-safe!)
        ne = fbm(S2, S2, 641, 4)
        glow = np.clip((ne - 0.30) * 1.9, 0.0, 1.0)
        em_rgb = np.stack([0.98 * glow, 0.34 * (glow ** 1.3), 0.06 * (glow ** 1.6)], axis=-1)
        em_alb = np.clip(np.stack([0.14 + 0.64 * glow, 0.06 + 0.26 * glow, 0.05 + 0.06 * glow], axis=-1), 0.0, 1.0)
        mat_embers = make_pbr_mat(
            "kor_brazier_embers", tmp_dir, em_alb, height_to_normal(ne, 2.8),
            emissive=np.clip(em_rgb, 0.0, 1.0), emissive_strength=0.70,
            metallic=0.0, roughness=0.78,
            extras={"pulse_hz": 0.65, "emissive_boost": 0.70},
        )

        bm_stone, bm_bronze, bm_iron, bm_coal, bm_embers = (bmesh.new() for _ in range(5))

        # Stepped octagonal Sith tomb sarcophagus plinth (Z=0.0..1.08)
        add_octa_prism(bm_stone, (0.0, 0.0, 0.14), (1.50, 1.50), 0.28, chamfer=0.34, bevel=0.025)
        add_octa_prism(bm_stone, (0.0, 0.0, 0.42), (1.18, 1.18), 0.30, chamfer=0.32, bevel=0.022)
        add_tapered_prism_4(bm_stone, 0.56, 1.08, (0.98, 0.98), (0.82, 0.82), chamfer=0.26)
        # Heavy bronze ritual collar + 4 forged-iron sarcophagus hanging rings
        add_torus_ring(bm_bronze, (0.0, 0.0, 1.08), 0.48, 0.055, major_segs=28, minor_segs=10)
        for k in range(4):
            a = k * math.pi * 0.5
            ca, sa = math.cos(a), math.sin(a)
            add_beveled_box(bm_iron, (ca * 0.48, sa * 0.48, 0.80), (0.14, 0.14, 0.14), bevel=0.015, rot_xyz=(0.0, 0.0, a))
            add_torus_ring(
                bm_iron, (ca * 0.54, sa * 0.54, 0.68), 0.11, 0.022,
                major_segs=18, minor_segs=8, rot_xyz=(math.pi * 0.5, 0.0, a + math.pi * 0.5),
            )

        # Wide hammered corroded-bronze ritual fire-bowl (Z=1.08..1.88; strictly sloped rim -> 0 degenerate UV tris!)
        bowl_prof = [
            (0.32, 1.08), (0.44, 1.16), (0.60, 1.38), (0.69, 1.66),
            (0.74, 1.82), (0.735, 1.885), (0.655, 1.860), (0.58, 1.62),
            (0.42, 1.48), (0.04, 1.44),
        ]
        add_lathe(bm_bronze, bowl_prof, segs=28, center=(0.0, 0.0, 0.0), cap_bottom=True, cap_top=False)
        add_torus_ring(bm_iron, (0.0, 0.0, 1.84), 0.72, 0.036, major_segs=28, minor_segs=10)

        # 4 sweeping brutalist forged-iron claw buttresses cradling the fire-bowl + 8 iron crown spikes
        for k in range(4):
            a = k * math.pi * 0.5 + math.pi * 0.25
            ca, sa = math.cos(a), math.sin(a)
            claw_pts = [
                (ca * 0.68, sa * 0.68, 0.26),
                (ca * 0.58, sa * 0.58, 0.92),
                (ca * 0.78, sa * 0.78, 1.56),
                (ca * 0.76, sa * 0.76, 1.98),
                (ca * 0.64, sa * 0.64, 2.12),
            ]
            add_swept_polyline(bm_iron, claw_pts, wx=0.095, wy=0.115, up_hint=(-sa, ca, 0.0))
        for k in range(8):
            a = k * (math.tau / 8.0)
            ca, sa = math.cos(a), math.sin(a)
            add_tube_between(bm_iron, (ca * 0.71, sa * 0.71, 1.84), (ca * 0.77, sa * 0.77, 2.02), 0.028, segs=6, r1=0.006)

        # Recessed smoldering crimson-amber ember hearth + jagged charred coal mound inside the bowl
        add_cylinder(bm_embers, (0.0, 0.0, 1.75), 0.55, 0.50, 0.14, segs=20, cyl_uv=True)
        add_sculpted_rock(bm_embers, (0.0, 0.0, 1.88), (0.36, 0.34, 0.14), subdiv=2, seed=643, flatten_bottom=True)
        for cp, cr, cs in [
            ((0.06, 0.04, 1.95), (0.20, 0.18, 0.17), 647),
            ((0.30, 0.22, 1.85), (0.17, 0.15, 0.14), 653),
            ((-0.28, 0.24, 1.84), (0.18, 0.15, 0.14), 659),
            ((0.22, -0.30, 1.85), (0.16, 0.17, 0.13), 661),
            ((-0.26, -0.26, 1.86), (0.17, 0.15, 0.15), 673),
            ((0.02, 0.38, 1.82), (0.14, 0.13, 0.11), 677),
            ((-0.38, -0.02, 1.82), (0.15, 0.13, 0.11), 683),
        ]:
            add_sculpted_rock(bm_coal, cp, cr, subdiv=1, seed=cs, flatten_bottom=True)

        return [
            make_mesh_obj("kor_brazier_stone", bm_stone, mat_stone, smooth=False),
            make_mesh_obj("kor_brazier_bronze", bm_bronze, mat_bronze, smooth=True),
            make_mesh_obj("kor_brazier_iron", bm_iron, mat_iron, smooth=True),
            make_mesh_obj("kor_brazier_coal", bm_coal, mat_coal, smooth=False),
            make_mesh_obj("kor_brazier_embers", bm_embers, mat_embers, smooth=True),
        ]

    # ========================================================================
    # PROP 6: pr_kor_salvage_rig.glb
    # ========================================================================
    def build_kor_salvage_rig(tmp_dir: Path) -> list[bpy.types.Object]:
        S = 512
        yy, xx = np.mgrid[0:S, 0:S].astype(np.float32) / S
        n1 = fbm(S, S, 701, 5)
        n2 = fbm(S, S, 709, 4)
        br = brushed_noise(S, S, 719, horiz=True)
        seams = np.maximum(
            (np.abs((xx * 2.0) % 1.0 - 0.5) > 0.488).astype(np.float32),
            (np.abs((yy * 2.0) % 1.0 - 0.5) > 0.488).astype(np.float32),
        )
        chip = np.clip((n1 - 0.64) * 4.5, 0.0, 1.0) * (1.0 - seams)
        sand = np.clip((n2 - 0.46) * 2.3, 0.0, 1.0)

        # Sandblasted Czerka industrial ochre-orange durasteel
        oc_rgb = np.stack([
            (0.56 + 0.10 * br - 0.10 * seams - 0.04 * sand) * (1.0 - chip) + 0.54 * chip,
            (0.32 + 0.07 * br - 0.08 * seams - 0.06 * sand) * (1.0 - chip) + 0.54 * chip,
            (0.14 + 0.04 * br - 0.06 * seams + 0.02 * sand) * (1.0 - chip) + 0.56 * chip,
        ], axis=-1)
        oc_orm = np.stack([
            np.clip(0.94 - 0.42 * seams - 0.16 * sand, 0.38, 1.0),
            np.clip(0.52 + 0.30 * sand - 0.26 * chip, 0.22, 0.92),
            np.clip(0.34 + 0.54 * chip - 0.18 * sand, 0.08, 0.92),
        ], axis=-1)
        mat_ochre = make_pbr_mat("kor_czerka_ochre", tmp_dir, np.clip(oc_rgb, 0, 1), height_to_normal(0.56 + 0.10 * br - 0.40 * seams, 2.6), oc_orm)

        # Weathered Czerka equipment plaque with canon Aurebesh CZERKA + hazard chevrons (ZERO English!)
        v_up = 1.0 - yy
        bdr = ((xx < 0.045) | (xx > 0.955) | (v_up < 0.06) | (v_up > 0.94)).astype(np.float32)
        haz = ((v_up > 0.10) & (v_up < 0.24) & (xx > 0.06) & (xx < 0.94) & ((((xx * 10.0 + v_up * 3.0) % 1.0) < 0.5))).astype(np.float32)
        aur_cz = render_aurebesh_text(S, S, "CZERKA", 0.10, 0.90, 0.46, 0.80, stroke=0.012)
        aur_sub = render_aurebesh_text(S, S, "SURVEY", 0.14, 0.86, 0.28, 0.41, stroke=0.008)
        ink = np.clip(aur_cz + aur_sub * 0.82, 0.0, 1.0)
        pq_rgb = np.stack([
            0.22 + 0.06 * br + 0.52 * haz + 0.56 * ink + 0.14 * bdr,
            0.18 + 0.05 * br + 0.36 * haz + 0.48 * ink + 0.14 * bdr,
            0.15 + 0.04 * br + 0.08 * haz + 0.34 * ink + 0.14 * bdr,
        ], axis=-1)
        pq_orm = np.stack([
            np.clip(0.92 - 0.24 * bdr, 0.48, 1.0),
            np.clip(0.48 + 0.20 * sand - 0.14 * ink, 0.24, 0.86),
            np.clip(0.44 + 0.28 * bdr - 0.22 * ink, 0.12, 0.84),
        ], axis=-1)
        mat_plaque = make_pbr_mat(
            "kor_czerka_plaque", tmp_dir, np.clip(pq_rgb, 0, 1),
            height_to_normal(0.5 + 0.12 * bdr + 0.08 * ink, 2.0), pq_orm,
        )

        # Sandblasted brushed tripod steel
        S2 = 256
        nd = fbm(S2, S2, 727, 4)
        bd = brushed_noise(S2, S2, 733, horiz=True)
        st_rgb = np.stack([0.36 + 0.10 * bd + 0.08 * nd, 0.34 + 0.09 * bd + 0.05 * nd, 0.33 + 0.08 * bd + 0.03 * nd], axis=-1)
        st_orm = np.stack([np.clip(0.88 + 0.10 * nd, 0.50, 1.0), np.clip(0.36 + 0.24 * nd, 0.22, 0.78), np.clip(0.84 - 0.20 * nd, 0.48, 0.92)], axis=-1)
        mat_steel = make_pbr_mat("kor_rig_steel", tmp_dir, np.clip(st_rgb, 0, 1), height_to_normal(0.5 + 0.14 * bd, 2.0), st_orm)

        # Dust-caked dark rubber cables & footpad grips
        rb_rgb = np.stack([0.14 + 0.06 * nd, 0.11 + 0.04 * nd, 0.10 + 0.03 * nd], axis=-1)
        rb_orm = np.stack([np.clip(0.82 + 0.16 * nd, 0.48, 1.0), np.clip(0.80 + 0.14 * (1.0 - nd), 0.68, 0.96), np.full((S2, S2), 0.02, dtype=np.float32)], axis=-1)
        mat_rubber = make_pbr_mat("kor_rig_rubber", tmp_dir, np.clip(rb_rgb, 0, 1), height_to_normal(0.5 + 0.15 * nd, 2.2), rb_orm)

        # Tarnished brass clamps & elevation lock knobs
        br_rgb = np.stack([0.64 + 0.14 * bd, 0.48 + 0.10 * bd, 0.22 + 0.06 * bd], axis=-1)
        br_orm = np.stack([np.full((S2, S2), 0.88, dtype=np.float32), np.clip(0.30 + 0.20 * (1.0 - bd), 0.18, 0.58), np.full((S2, S2), 0.88, dtype=np.float32)], axis=-1)
        mat_brass = make_pbr_mat("kor_rig_brass", tmp_dir, np.clip(br_rgb, 0, 1), height_to_normal(0.5 + 0.14 * bd, 1.6), br_orm)

        # Recessed caged warm halogen floodlight lens (emissiveFactor <= 0.72 bloom-safe!)
        y2, x2 = np.mgrid[0:S2, 0:S2].astype(np.float32) / S2
        r2 = np.sqrt((x2 - 0.5) ** 2 + (y2 - 0.5) ** 2)
        fresnel = 0.84 + 0.16 * np.cos(r2 * math.tau * 8.0)
        fl_em = np.stack([0.96 * fresnel, 0.78 * fresnel, 0.45 * fresnel], axis=-1)
        mat_lens = make_pbr_mat(
            "kor_flood_lens", tmp_dir, np.clip(fl_em, 0, 1),
            emissive=np.clip(fl_em, 0, 1.0), emissive_strength=0.72,
            metallic=0.05, roughness=0.18, double_sided=True,
        )

        bm_ochre, bm_plaque, bm_steel, bm_rubber, bm_brass, bm_lens = (bmesh.new() for _ in range(6))

        # 3 heavy splayed telescopic steel tripod legs (rotated -30 deg so front -Y CZERKA plaque is 100% unobstructed!)
        hub_z = 1.24
        for k in range(3):
            a = k * (math.tau / 3.0) + math.radians(-30.0)
            ca, sa = math.cos(a), math.sin(a)
            p_top = (ca * 0.16, sa * 0.16, hub_z)
            p_mid = (ca * 0.50, sa * 0.50, 0.62)
            p_bot = (ca * 0.76, sa * 0.76, 0.06)
            add_tube_between(bm_steel, p_top, p_mid, 0.044, segs=12, r1=0.038)
            add_tube_between(bm_steel, p_mid, p_bot, 0.030, segs=12, r1=0.026)
            # Telescoping brass locking collar at knee joint
            add_cylinder(bm_brass, p_mid, 0.052, 0.052, 0.09, segs=12)
            # Folding center tension strut
            add_tube_between(bm_steel, (ca * 0.14, sa * 0.14, 0.52), p_mid, 0.018, segs=8)
            # Articulated dust-caked anchor footpad grounded at Z=0.0
            add_cylinder(bm_rubber, (p_bot[0], p_bot[1], 0.025), 0.14, 0.12, 0.05, segs=14)
            add_cylinder(bm_steel, (p_bot[0], p_bot[1], 0.065), 0.09, 0.06, 0.04, segs=12)

        # Central suspended armored Czerka generator/battery pack (Z=0.44..1.04)
        add_beveled_box(bm_ochre, (0.0, 0.0, 0.74), (0.56, 0.46, 0.58), bevel=0.024)
        add_beveled_box(bm_rubber, (0.0, 0.0, 0.45), (0.60, 0.50, 0.06), bevel=0.012)
        add_beveled_box(bm_rubber, (0.0, 0.0, 1.03), (0.60, 0.50, 0.06), bevel=0.012)
        add_louver_vent(bm_steel, bm_ochre, (0.29, 0.0, 0.74), 0.30, 0.36, depth=0.025, n_slats=5, rot_xyz=(0.0, 0.0, math.pi * 0.5))
        add_louver_vent(bm_steel, bm_ochre, (-0.29, 0.0, 0.74), 0.30, 0.36, depth=0.025, n_slats=5, rot_xyz=(0.0, 0.0, -math.pi * 0.5))
        add_clasp_latch(bm_steel, bm_brass, (-0.18, -0.24, 0.56), w=0.06, h=0.09)
        add_clasp_latch(bm_steel, bm_brass, (0.18, -0.24, 0.56), w=0.06, h=0.09)

        # Front (-Y) Aurebesh CZERKA identification plate (100% unobstructed between splayed front legs!)
        # Rear (+Y) battery cooling louver panel behind rear tripod leg
        add_beveled_box(bm_steel, (0.0, -0.236, 0.80), (0.44, 0.024, 0.24), bevel=0.006)
        add_quad_panel(bm_plaque, (0.0, -0.250, 0.80), 0.39, 0.19, rot_xyz=(0.0, 0.0, 0.0))
        add_louver_vent(bm_steel, bm_ochre, (0.0, 0.238, 0.74), 0.36, 0.34, depth=0.024, n_slats=5, rot_xyz=(0.0, 0.0, math.pi))

        # Ground-penetrating conical seismic scanner probe hanging cleanly beneath battery pack
        add_cylinder(bm_steel, (0.0, 0.0, 0.34), 0.10, 0.14, 0.16, segs=16)
        add_cylinder(bm_brass, (0.0, 0.0, 0.20), 0.02, 0.09, 0.14, segs=14)

        # Central telescoping mast (Z=1.04..2.28) + brass lock collars + coiled power cable
        add_cylinder(bm_steel, (0.0, 0.0, 1.38), 0.062, 0.056, 0.68, segs=16)
        add_cylinder(bm_brass, (0.0, 0.0, 1.24), 0.18, 0.16, 0.12, segs=16)
        add_cylinder(bm_brass, (0.0, 0.0, 1.72), 0.074, 0.074, 0.08, segs=16)
        add_cylinder(bm_steel, (0.0, 0.0, 2.00), 0.044, 0.042, 0.56, segs=14)
        cable_pts = [(0.16, -0.14, 1.02)]
        for s in range(1, 15):
            t = s / 14.0
            ang = t * math.tau * 2.5
            cable_pts.append((0.088 * math.cos(ang), 0.088 * math.sin(ang), 1.08 + t * 1.16))
        add_pipe_curve(bm_rubber, cable_pts, 0.015, segs=8)

        # Horizontal dual-yoke floodlight crossbar (Z=2.28)
        add_beveled_box(bm_ochre, (0.0, 0.0, 2.28), (1.06, 0.10, 0.10), bevel=0.015)
        add_cylinder(bm_brass, (0.0, 0.0, 2.28), 0.085, 0.085, 0.14, segs=14)

        # Twin angled Czerka heavy rectangular archaeological floodlight housings w/ recessed caged lenses!
        for sx, yaw_l in [(-0.36, 0.14), (0.36, -0.14)]:
            m_l = Matrix.Translation(Vector((sx, -0.04, 2.48))) @ Euler((math.radians(-10.0), 0.0, yaw_l), "XYZ").to_matrix().to_4x4()
            rot_l = tuple(Euler((math.radians(-10.0), 0.0, yaw_l), "XYZ"))
            # U-yoke support arms
            add_tube_between(bm_steel, (sx - 0.16, 0.0, 2.30), tuple(m_l @ Vector((-0.18, 0.0, 0.0))), 0.018, segs=8)
            add_tube_between(bm_steel, (sx + 0.16, 0.0, 2.30), tuple(m_l @ Vector((0.18, 0.0, 0.0))), 0.018, segs=8)
            add_cylinder(bm_brass, tuple(m_l @ Vector((0.19, 0.0, 0.0))), 0.032, 0.032, 0.04, segs=10, rot_xyz=(0.0, math.pi * 0.5, yaw_l))
            # Armored floodlight housing body + rear heat-sink fins
            add_beveled_box(bm_ochre, tuple(m_l @ Vector((0.0, 0.04, 0.0))), (0.34, 0.24, 0.24), bevel=0.018, rot_xyz=rot_l)
            add_beveled_box(bm_steel, tuple(m_l @ Vector((0.0, 0.16, 0.0))), (0.28, 0.05, 0.18), bevel=0.008, rot_xyz=rot_l)
            # Protective upper visor hood & side shrouds
            add_beveled_box(bm_steel, tuple(m_l @ Vector((0.0, -0.10, 0.125))), (0.36, 0.12, 0.024), bevel=0.004, rot_xyz=rot_l)
            add_beveled_box(bm_steel, tuple(m_l @ Vector((0.0, -0.10, -0.125))), (0.36, 0.10, 0.024), bevel=0.004, rot_xyz=rot_l)
            # Recessed warm halogen lens
            add_quad_panel(bm_lens, tuple(m_l @ Vector((0.0, -0.084, 0.0))), 0.27, 0.17, rot_xyz=rot_l)
            # 3 dark-steel protective horizontal louver guard bars across the lens face (grounded hardware!)
            for bz in (-0.055, 0.0, 0.055):
                add_beveled_box(bm_steel, tuple(m_l @ Vector((0.0, -0.106, bz))), (0.30, 0.016, 0.016), bevel=0.003, rot_xyz=rot_l)

        # Side optical geological survey scanner pod mounted on center mast (Z=2.04)
        add_cylinder(bm_steel, (0.0, -0.14, 2.04), 0.068, 0.075, 0.24, segs=16, rot_xyz=(math.pi * 0.5, 0.0, 0.0))
        add_cylinder(bm_brass, (0.0, -0.25, 2.04), 0.060, 0.054, 0.04, segs=16, rot_xyz=(math.pi * 0.5, 0.0, 0.0))

        return [
            make_mesh_obj("kor_rig_ochre", bm_ochre, mat_ochre, smooth=False),
            make_mesh_obj("kor_rig_plaque", bm_plaque, mat_plaque, smooth=False, recalc=False),
            make_mesh_obj("kor_rig_steel", bm_steel, mat_steel, smooth=True),
            make_mesh_obj("kor_rig_rubber", bm_rubber, mat_rubber, smooth=True),
            make_mesh_obj("kor_rig_brass", bm_brass, mat_brass, smooth=True),
            make_mesh_obj("kor_rig_lens", bm_lens, mat_lens, smooth=False, recalc=False),
        ]

    builders = [
        ("pr_dan_enclave_colonnade", build_dan_enclave_colonnade),
        ("pr_dan_khoonda_relay", build_dan_khoonda_relay),
        ("pr_dan_field_shrine", build_dan_field_shrine),
        ("pr_kor_sith_obelisk", build_kor_sith_obelisk),
        ("pr_kor_tomb_brazier", build_kor_tomb_brazier),
        ("pr_kor_salvage_rig", build_kor_salvage_rig),
    ]

    with tempfile.TemporaryDirectory(prefix="pr_dan_kor_pbr_") as td:
        tmp_dir = Path(td)
        for stem, fn in builders:
            if only_stems and stem not in only_stems:
                continue
            clear_scene()
            objs = [o for o in fn(tmp_dir) if o is not None]
            out_glb = models_dir / f"{stem}.glb"
            bmin, bmax = export_odyssey_glb(objs, out_glb, target_min_z=0.0)
            sx, sy, sz = bmax[0] - bmin[0], bmax[1] - bmin[1], bmax[2] - bmin[2]
            kb = out_glb.stat().st_size / 1024.0
            print(
                f"  wrote {out_glb.name:30s} ({kb:6.1f} KB) | "
                f"size=({sx:5.2f}, {sy:5.2f}, {sz:5.2f}) | "
                f"min_z={bmin[2]:+6.3f} max_z={bmax[2]:+6.3f}"
            )


def main(argv: list[str]) -> int:
    ap = argparse.ArgumentParser(description="Wave 5B Dantooine & Korriban 3951 BBY PBR Overhaul Builder")
    ap.add_argument("--check-layout", action="store_true", help="Verify all placements against retail .lyt/.wok/.git")
    ap.add_argument("--write-toml", action="store_true", help="Write tools/assets/dantooine_korriban_overhaul_fragment.toml")
    ap.add_argument("--pack-dir", type=Path, default=None, help="Output worktree pack directory for GLB exports")
    ap.add_argument("--only", type=str, default="", help="Comma-separated subset of stems to build")
    args = ap.parse_args(argv)

    if args.check_layout:
        rc = check_layout_against_retail()
        if rc != 0:
            return rc

    if args.write_toml:
        toml_path = Path(__file__).resolve().parent / "dantooine_korriban_overhaul_fragment.toml"
        text = emit_toml_text()
        assert text.isascii(), "TOML fragment must be strictly pure ASCII"
        toml_path.write_text(text, encoding="utf-8", newline="\n")
        print(f"[TOML] Wrote {toml_path} ({len(PLACEMENTS)} placements, pure ASCII).")

    if args.pack_dir is not None:
        only_set = {s.strip() for s in args.only.split(",") if s.strip()} or None
        build_all_glbs(args.pack_dir, only_stems=only_set)

    return 0


if __name__ == "__main__":
    cli_args = sys.argv[sys.argv.index("--") + 1 :] if "--" in sys.argv else sys.argv[1:]
    try:
        sys.exit(main(cli_args))
    except Exception as exc:
        import traceback

        traceback.print_exc()
        sys.exit(1)
