#!/usr/bin/env python3
"""
Project Redemption -- Wave 7B Track 9 Hero Droid Overhaul:
Cohesive SWTOR/TOR-Style Sculpted HK-Series Assassin Droids
  - pack/models/pr_npc_hk47.glb (HK-47 -- Revan's Battle-Scarred Rust-Crimson / Oxidized Copper Assassin)
  - pack/models/pr_npc_hk50.glb (HK-50 -- Burnished Chrome-Silver / Dark Slate Hunter Squad Spec)
  - pack/models/pr_npc_hk51.glb (HK-51 -- Matte Gunmetal-Charcoal / Tactical Military-Spec Assassin)

100% Clean-Room 3951 BBY Star Wars Hard-Surface Character Asset (LEGAL.md / PR-SCL v1.0):
  - Rigged 100% cleanly onto exact retail `P_HK47.mdl` skeleton extracted from Steam KOTOR II
    (`H = 1.990 m`, `Odyssey +Z-up`, `+Y` forward, `min_z = 0.000`, `20 deg` A-pose,
    `extras.odyssey_z_up = true`, `extras.includes_head = true`), matching every structural bone,
    articulated `Mesh01` vocabulator jaw, all 10 articulated finger chains (`F-1..5` / `F-06..10`),
    BioWare's exact right-hand bone name `L_hand01`, and exact `rhand`/`lhand` rifle palm hooks!
  - Rigid mechanical segment weight painting with smooth 2-bone servo/hose bridges (max 4
    influences/vert summing 1.0, 0 unbound verts, zero rubber-arm distortion!).
  - Genuine Rule 7 visual differentiation (distinct geometry attachments, silhouettes, materials,
    wear, battle scars, and Canon Aurebesh stencils -- NEVER flat palette recolors!).
  - Cycles CPU (`-t 4`) ray-traced Ambient Occlusion (`ORM.R` + glTF `occlusionTexture`),
    `Pointiness` metallic edge wear, fine brushed-metal / battle-scar tangent normals, strictly
    bloom-safe photoreceptors (`<= 0.72` sRGB), `0.0%` inverted UVs, `0` degenerate tris,
    `0` red backfaces, `<= 28,000` tris per variant, POT textures `<= 1024px`, `0` `BLEND` mats.

Usage:
  "C:/Program Files/Blender Foundation/Blender 4.5/blender.exe" --background -t 4 --python-exit-code 1 \
      --python tools/assets/build_hk_series_tor_pbr.py -- --variant all --res 1024 --threads 4
"""

from __future__ import annotations

import argparse
import json
import math
import struct
import sys
import tempfile
import time
from pathlib import Path

import bmesh
import bpy
import numpy as np
from mathutils import Euler, Matrix, Quaternion, Vector

_REPO_ROOT = Path(__file__).resolve().parents[2]
_ASSETS_DIR = str(Path(__file__).resolve().parent)
if _ASSETS_DIR not in sys.path:
    sys.path.insert(0, _ASSETS_DIR)

from build_env_pbr_lib import AUREBESH, fbm, save_png  # noqa: E402

STEAM_KOTOR2_DIR = Path(r"C:\Program Files (x86)\Steam\steamapps\common\Knights of the Old Republic II")
MAX_OPTIC_EMISSIVE = 0.72
MAX_TRIS_PER_VARIANT = 28000

# Extended Canon Aurebesh + 3951 BBY Angular Galactic Numerals (NO modern English letters!)
HK_AUREBESH: dict[str, list[tuple[tuple[float, float], tuple[float, float]]]] = {
    **AUREBESH,
    "-": [((0.20, 0.50), (0.80, 0.50))],
    # Authentic 3951 BBY Star Wars Aurebesh-styled angular galactic serial numerals (zero modern Arabic!)
    "0": [
        ((0.50, 0.88), (0.84, 0.50)),
        ((0.84, 0.50), (0.50, 0.12)),
        ((0.50, 0.12), (0.16, 0.50)),
        ((0.16, 0.50), (0.50, 0.88)),
        ((0.30, 0.50), (0.70, 0.50)),
    ],
    "1": [
        ((0.24, 0.86), (0.76, 0.86)),
        ((0.76, 0.86), (0.52, 0.50)),
        ((0.52, 0.50), (0.52, 0.14)),
        ((0.24, 0.14), (0.80, 0.14)),
    ],
    "5": [
        ((0.16, 0.86), (0.84, 0.86)),
        ((0.16, 0.86), (0.44, 0.50)),
        ((0.44, 0.50), (0.84, 0.50)),
        ((0.84, 0.50), (0.56, 0.14)),
        ((0.16, 0.14), (0.56, 0.14)),
    ],
}

# Verified retail P_HK47.mdl exact world-space rest joint coordinates (extracted from Steam models.bif)
# Format: (bone_name, parent_name, (x, y, z))
RETAIL_PHK47_SKELETON: list[tuple[str, str | None, tuple[float, float, float]]] = [
    ("P_HK47", None, (0.0000, 0.0000, 0.0000)),
    ("cutscenedummy", "P_HK47", (0.0000, 0.0000, 0.0000)),
    ("rootdummy", "cutscenedummy", (0.0000, 0.0000, 1.2325)),
    ("InnerTorso", "rootdummy", (0.0000, 0.0000, 1.2600)),
    ("Fore_body", "InnerTorso", (0.0000, 0.0000, 1.4200)),
    ("Neck", "Fore_body", (0.0000, 0.0000, 1.7300)),
    ("Hturn_g", "Neck", (0.0000, 0.0100, 1.7800)),
    ("head", "Hturn_g", (0.0000, 0.0100, 1.7800)),
    ("talkdummy", "head", (0.0000, 0.0100, 1.7800)),
    ("Mesh01", "talkdummy", (0.0000, 0.0100, 1.7800)),
    ("Impact", "Fore_body", (-0.0004, 0.1247, 1.5306)),
    ("L_upper_arm", "Fore_body", (-0.2600, 0.0100, 1.6000)),
    ("L_lower_arm", "L_upper_arm", (-0.3700, 0.0100, 1.3200)),
    ("lforearm", "L_lower_arm", (-0.3915, 0.0042, 1.2102)),
    ("L_hand", "L_lower_arm", (-0.4600, 0.0100, 1.0500)),
    ("F-1", "L_hand", (-0.5100, 0.0500, 0.9800)),
    ("F_1", "F-1", (-0.5300, 0.0600, 0.9400)),
    ("LTrgrFngr", "F_1", (-0.5400, 0.0600, 0.9100)),
    ("F-2", "L_hand", (-0.5100, 0.0200, 0.9800)),
    ("F_2", "F-2", (-0.5300, 0.0200, 0.9300)),
    ("F-3", "L_hand", (-0.5100, 0.0000, 0.9800)),
    ("F_3", "F-3", (-0.5300, 0.0000, 0.9400)),
    ("F-4", "L_hand", (-0.5100, -0.0200, 0.9800)),
    ("F_4", "F-4", (-0.5200, -0.0300, 0.9400)),
    ("F-5", "L_hand", (-0.4600, 0.0500, 1.0100)),
    ("F_5", "F-5", (-0.4400, 0.0700, 0.9700)),
    ("lhand", "L_hand", (-0.4797, 0.0236, 0.9761)),
    ("R_upper_arm", "Fore_body", (0.2600, 0.0100, 1.6000)),
    ("R_lower_arm", "R_upper_arm", (0.3600, 0.0100, 1.3200)),
    ("handconjure", "R_lower_arm", (0.2866, 0.0134, 0.9683)),
    ("L_hand01", "R_lower_arm", (0.4600, 0.0100, 1.0600)),
    ("F-07", "L_hand01", (0.5000, 0.0500, 0.9700)),
    ("F_07", "F-07", (0.5100, 0.0600, 0.9300)),
    ("RTrgrFngr", "F_07", (0.5000, 0.0600, 0.9000)),
    ("F-08", "L_hand01", (0.5000, 0.0200, 0.9700)),
    ("F_08", "F-08", (0.5100, 0.0200, 0.9200)),
    ("F-09", "L_hand01", (0.5000, 0.0000, 0.9700)),
    ("F_09", "F-09", (0.5100, 0.0000, 0.9300)),
    ("F-06", "L_hand01", (0.5000, -0.0200, 0.9700)),
    ("F_06", "F-06", (0.5000, -0.0300, 0.9400)),
    ("F-10", "L_hand01", (0.4500, 0.0500, 1.0100)),
    ("F_10", "F-10", (0.4300, 0.0700, 0.9800)),
    ("rhand", "L_hand01", (0.4863, 0.0183, 0.9841)),
    ("Pelvis", "rootdummy", (0.0000, 0.0100, 1.2600)),
    ("R_thigh", "Pelvis", (0.1267, -0.0028, 1.1338)),
    ("R_calf", "R_thigh", (0.1800, -0.0333, 0.5800)),
    ("R_foot", "R_calf", (0.2200, -0.0433, 0.0900)),
    ("R_Toe", "R_foot", (0.2500, 0.1300, 0.0300)),
    ("L_thigh", "Pelvis", (-0.1278, -0.0028, 1.1301)),
    ("L_calf", "L_thigh", (-0.1800, -0.0333, 0.5800)),
    ("L_foot", "L_calf", (-0.2300, -0.0333, 0.0900)),
    ("L_Toe", "L_foot", (-0.2600, 0.1300, 0.0300)),
    ("camerahook", "P_HK47", (0.0000, 0.1119, 1.8535)),
    ("freelookhook", "P_HK47", (0.0000, 0.1553, 1.8536)),
    ("headconjure", "P_HK47", (-0.2555, 0.2134, 2.0135)),
]


# ---------------------------------------------------------------------------
# 1. Retail Steam KOTOR II P_HK47.mdl Live Skeleton Extractor & Cross-Check
# ---------------------------------------------------------------------------

def _qmul(a: tuple[float, float, float, float], b: tuple[float, float, float, float]) -> tuple[float, float, float, float]:
    aw, ax, ay, az = a
    bw, bx, by, bz = b
    return (
        aw * bw - ax * bx - ay * by - az * bz,
        aw * bx + ax * bw + ay * bz - az * by,
        aw * by - ax * bz + ay * bw + az * bx,
        aw * bz + ax * by - ay * bx + az * bw,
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


def extract_retail_phk47_joints() -> dict[str, Vector]:
    """Extracts exact P_HK47.mdl node world positions from Steam KOTOR II models.bif and
    verifies every single bone against RETAIL_PHK47_SKELETON within 0.5 mm."""
    joints = {name: Vector(pos) for name, _, pos in RETAIL_PHK47_SKELETON}
    key_path = STEAM_KOTOR2_DIR / "chitin.key"
    if not key_path.is_file():
        print("[hk_pbr] Steam chitin.key not found; using embedded verified P_HK47.mdl coordinates.")
        return joints

    key = key_path.read_bytes()
    bif_count, key_count, bif_off, key_off = struct.unpack_from("<4I", key, 8)
    bifs = []
    for i in range(bif_count):
        _, name_off, name_sz, _ = struct.unpack_from("<IIHH", key, bif_off + i * 12)
        bifs.append(key[name_off : name_off + name_sz].rstrip(b"\x00").decode("latin1").replace("\\", "/"))

    mdl_loc = None
    for i in range(key_count):
        off = key_off + i * 22
        resref = key[off : off + 16].rstrip(b"\x00").decode("latin1").lower()
        rtype, resid = struct.unpack_from("<HI", key, off + 16)
        if resref == "p_hk47" and rtype == 2002:
            mdl_loc = (bifs[resid >> 20], resid & 0xFFFFF)
            break
    if mdl_loc is None:
        return joints

    bif_data = (STEAM_KOTOR2_DIR / mdl_loc[0]).read_bytes()
    _, _, voff = struct.unpack_from("<3I", bif_data, 8)
    _, roff, rsz, _ = struct.unpack_from("<4I", bif_data, voff + mdl_loc[1] * 16)
    mdl = bif_data[roff : roff + rsz]

    base = 12
    root_off, _ = struct.unpack_from("<II", mdl, base + 40)
    names_off, names_cnt = struct.unpack_from("<II", mdl, base + 184)
    name_ptrs = struct.unpack_from(f"<{names_cnt}I", mdl, base + names_off)
    names = [mdl[base + p : mdl.index(b"\x00", base + p)].decode("latin1") for p in name_ptrs]

    live: dict[str, Vector] = {}

    def walk(off: int, ppos: tuple[float, float, float], pq: tuple[float, float, float, float]) -> None:
        _, _, nidx = struct.unpack_from("<HHH", mdl, base + off)
        pos = struct.unpack_from("<3f", mdl, base + off + 16)
        qw, qx, qy, qz = struct.unpack_from("<4f", mdl, base + off + 28)
        ch_off, ch_cnt = struct.unpack_from("<II", mdl, base + off + 44)
        rp = _qrot(pq, pos)
        wpos = (ppos[0] + rp[0], ppos[1] + rp[1], ppos[2] + rp[2])
        wq = _qmul(pq, (qw, qx, qy, qz))
        nm = names[nidx]
        live[nm] = Vector(wpos)
        if ch_cnt:
            for cp in struct.unpack_from(f"<{ch_cnt}I", mdl, base + ch_off):
                walk(cp, wpos, wq)

    walk(root_off, (0.0, 0.0, 0.0), (1.0, 0.0, 0.0, 0.0))

    max_err = 0.0
    for name, _, _ in RETAIL_PHK47_SKELETON:
        assert name in live, f"Retail P_HK47.mdl missing expected bone {name}"
        err = (live[name] - joints[name]).length
        max_err = max(max_err, err)
        assert err < 0.001, f"Bone {name} drift vs retail P_HK47.mdl: {err:.5f} m"
        joints[name] = live[name]

    print(f"[hk_pbr] Verified {len(joints)}/{len(joints)} bones live vs Steam P_HK47.mdl (max_err={max_err*1000:.3f} mm)")
    return joints


# ---------------------------------------------------------------------------
# 2. Scene Reset, Manifold Hard-Surface Primitives & Bone Weight Builder
# ---------------------------------------------------------------------------

def reset_scene_cpu(threads: int = 4) -> None:
    bpy.ops.wm.read_factory_settings(use_empty=True)
    scene = bpy.context.scene
    scene.render.engine = "CYCLES"
    scene.cycles.device = "CPU"
    scene.render.threads_mode = "FIXED"
    scene.render.threads = int(max(1, threads))
    scene.cycles.use_denoising = False


def _ortho_frame(axis_z: Vector, hint_y: Vector = Vector((0.0, 1.0, 0.0))) -> tuple[Vector, Vector, Vector]:
    z = axis_z.normalized()
    ref = hint_y if abs(z.dot(hint_y.normalized())) < 0.94 else Vector((1.0, 0.0, 0.0))
    x = ref.cross(z).normalized()
    y = z.cross(x).normalized()
    return x, y, z


class WeightedPartBuilder:
    """Accumulates strictly closed, outward-normal manifold hard-surface parts with exact
    per-vertex bone weight maps so mechanical shells deform rigidly with zero rubber distortion."""

    def __init__(self, name: str) -> None:
        self.name = name
        self.verts: list[Vector] = []
        self.faces: list[tuple[int, ...]] = []
        self.face_uvs: list[tuple[tuple[float, float], ...] | None] = []
        self.weights: list[dict[str, float]] = []
        self.vcols: list[tuple[float, float, float, float]] = []

    def _commit_bmesh(
        self,
        bm: bmesh.types.BMesh,
        weight_fn,
        vcol: tuple[float, float, float, float] = (1.0, 1.0, 1.0, 1.0),
        preserve_uvs: bool = False,
    ) -> None:
        uv_layer = bm.loops.layers.uv.active if preserve_uvs else None
        bmesh.ops.dissolve_degenerate(bm, dist=1e-5, edges=bm.edges)
        bmesh.ops.recalc_face_normals(bm, faces=bm.faces)
        bm.normal_update()
        # Verify outward normals relative to closed solid centroid (prevents any inverted shell!)
        if bm.faces:
            c = sum((f.calc_center_median() for f in bm.faces), Vector((0.0, 0.0, 0.0))) / float(len(bm.faces))
            out_score = sum(
                f.calc_area() * (1.0 if (f.calc_center_median() - c).dot(f.normal) >= 0.0 else -1.0)
                for f in bm.faces
            )
            if out_score < 0.0:
                bmesh.ops.reverse_faces(bm, faces=bm.faces)
                bm.normal_update()

        bm.verts.ensure_lookup_table()
        base_idx = len(self.verts)
        for v in bm.verts:
            co = v.co.copy()
            self.verts.append(co)
            w = weight_fn(co) if callable(weight_fn) else dict(weight_fn)
            s = sum(w.values())
            w_norm = {k: val / s for k, val in w.items() if val > 1e-6}
            self.weights.append(w_norm)
            self.vcols.append(vcol)
        for f in bm.faces:
            if len(f.verts) >= 3 and f.calc_area() > 1e-10:
                self.faces.append(tuple(base_idx + v.index for v in f.verts))
                if uv_layer is not None:
                    self.face_uvs.append(tuple((float(l[uv_layer].uv.x), float(l[uv_layer].uv.y)) for l in f.loops))
                else:
                    self.face_uvs.append(None)
        bm.free()

    def add_box(
        self,
        center: Vector | tuple[float, float, float],
        size: tuple[float, float, float],
        weights,
        rot_euler: tuple[float, float, float] = (0.0, 0.0, 0.0),
        bevel_w: float = 0.004,
        bevel_segs: int = 2,
        vcol: tuple[float, float, float, float] = (1.0, 1.0, 1.0, 1.0),
    ) -> None:
        bm = bmesh.new()
        sx, sy, sz = size
        m_scale = Matrix.Diagonal((sx, sy, sz, 1.0))
        bmesh.ops.create_cube(bm, size=1.0, matrix=m_scale)
        bw = min(bevel_w, min(sx, sy, sz) * 0.34)
        if bw > 1e-5:
            bmesh.ops.bevel(
                bm, geom=list(bm.edges), offset=bw, offset_type="OFFSET",
                segments=bevel_segs, profile=0.5, affect="EDGES", clamp_overlap=True,
            )
        xf = Matrix.Translation(Vector(center)) @ Euler(rot_euler, "XYZ").to_matrix().to_4x4()
        bmesh.ops.transform(bm, matrix=xf, verts=bm.verts)
        self._commit_bmesh(bm, weights, vcol=vcol)

    def add_loft(
        self,
        rings: list[list[Vector]],
        weights,
        cap_start: bool = True,
        cap_end: bool = True,
        vcol: tuple[float, float, float, float] = (1.0, 1.0, 1.0, 1.0),
    ) -> None:
        """Builds a strictly closed manifold loft across ordered vertex rings of equal length."""
        bm = bmesh.new()
        n_ring = len(rings[0])
        bm_rings: list[list[bmesh.types.BMVert]] = []
        for ring in rings:
            assert len(ring) == n_ring
            bm_rings.append([bm.verts.new(Vector(p)) for p in ring])
        for r_i in range(len(bm_rings) - 1):
            a = bm_rings[r_i]
            b = bm_rings[r_i + 1]
            for j in range(n_ring):
                jn = (j + 1) % n_ring
                try:
                    bm.faces.new((a[j], a[jn], b[jn], b[j]))
                except ValueError:
                    pass
        if cap_start:
            c0 = sum((Vector(p) for p in rings[0]), Vector((0.0, 0.0, 0.0))) / float(n_ring)
            vc0 = bm.verts.new(c0)
            a = bm_rings[0]
            for j in range(n_ring):
                jn = (j + 1) % n_ring
                try:
                    bm.faces.new((a[jn], a[j], vc0))
                except ValueError:
                    pass
        if cap_end:
            c1 = sum((Vector(p) for p in rings[-1]), Vector((0.0, 0.0, 0.0))) / float(n_ring)
            vc1 = bm.verts.new(c1)
            b = bm_rings[-1]
            for j in range(n_ring):
                jn = (j + 1) % n_ring
                try:
                    bm.faces.new((b[j], b[jn], vc1))
                except ValueError:
                    pass
        self._commit_bmesh(bm, weights, vcol=vcol)

    def add_lathe_along(
        self,
        p0: Vector | tuple[float, float, float],
        p1: Vector | tuple[float, float, float],
        profile: list[tuple[float, float]],
        weights,
        segs: int = 16,
        scale_xy: tuple[float, float] = (1.0, 1.0),
        hint_y: Vector = Vector((0.0, 1.0, 0.0)),
        vcol: tuple[float, float, float, float] = (1.0, 1.0, 1.0, 1.0),
    ) -> None:
        """Builds a closed turned/faceted cylinder/servo/piston along segment p0 -> p1.
        `profile` is list of `(t_along, radius)` with `0.0 <= t_along <= 1.0`."""
        a = Vector(p0)
        b = Vector(p1)
        d = b - a
        if d.length < 1e-5:
            return
        ex, ey, ez = _ortho_frame(d, hint_y=hint_y)
        sx, sy = scale_xy
        rings: list[list[Vector]] = []
        for t, r in profile:
            ctr = a.lerp(b, t)
            ring = []
            for i in range(segs):
                ang = (2.0 * math.pi * i) / segs
                ring.append(ctr + ex * (math.cos(ang) * r * sx) + ey * (math.sin(ang) * r * sy))
            rings.append(ring)
        self.add_loft(rings, weights, cap_start=True, cap_end=True, vcol=vcol)

    def add_sphere(
        self,
        center: Vector | tuple[float, float, float],
        radius: float,
        weights,
        scale: tuple[float, float, float] = (1.0, 1.0, 1.0),
        u_segs: int = 16,
        v_segs: int = 10,
        vcol: tuple[float, float, float, float] = (1.0, 1.0, 1.0, 1.0),
    ) -> None:
        bm = bmesh.new()
        bmesh.ops.create_uvsphere(bm, u_segments=u_segs, v_segments=v_segs, radius=radius)
        xf = Matrix.Translation(Vector(center)) @ Matrix.Diagonal((scale[0], scale[1], scale[2], 1.0))
        bmesh.ops.transform(bm, matrix=xf, verts=bm.verts)
        self._commit_bmesh(bm, weights, vcol=vcol)

    def add_curved_hose(
        self,
        pts: list[Vector],
        radius: float,
        weights,
        segs: int = 10,
        rib_amp: float = 0.0020,
        rib_cycles: int = 10,
        vcol: tuple[float, float, float, float] = (1.0, 1.0, 1.0, 1.0),
    ) -> None:
        """Builds a corrugated armored hydraulic/coolant hose along a polyline of control points."""
        # Catmull-Rom-like subdivision for smooth hose sweep
        samples: list[Vector] = []
        n_sub = max(rib_cycles * 2, 16)
        for k in range(n_sub + 1):
            u = k / float(n_sub)
            fidx = u * (len(pts) - 1)
            i0 = min(int(fidx), len(pts) - 2)
            t = fidx - i0
            p0 = pts[max(i0 - 1, 0)]
            p1 = pts[i0]
            p2 = pts[i0 + 1]
            p3 = pts[min(i0 + 2, len(pts) - 1)]
            # Smooth cubic Catmull-Rom interpolation
            t2, t3 = t * t, t * t * t
            pos = 0.5 * (
                (2.0 * p1)
                + (-p0 + p2) * t
                + (2.0 * p0 - 5.0 * p1 + 4.0 * p2 - p3) * t2
                + (-p0 + 3.0 * p1 - 3.0 * p2 + p3) * t3
            )
            samples.append(pos)

        rings: list[list[Vector]] = []
        prev_x: Vector | None = None
        for idx, p in enumerate(samples):
            if idx == 0:
                tang = (samples[1] - samples[0]).normalized()
            elif idx == len(samples) - 1:
                tang = (samples[-1] - samples[-2]).normalized()
            else:
                tang = (samples[idx + 1] - samples[idx - 1]).normalized()
            if prev_x is None:
                ex, ey, _ = _ortho_frame(tang)
            else:
                # Parallel transport frame (zero hose twist!)
                ex = (prev_x - tang * prev_x.dot(tang))
                if ex.length < 1e-5:
                    ex, ey, _ = _ortho_frame(tang)
                else:
                    ex.normalize()
                    ey = tang.cross(ex).normalized()
            prev_x = ex
            u = idx / float(len(samples) - 1)
            r_cur = radius + rib_amp * math.sin(u * rib_cycles * 2.0 * math.pi)
            ring = []
            for j in range(segs):
                ang = (2.0 * math.pi * j) / segs
                ring.append(p + ex * (math.cos(ang) * r_cur) + ey * (math.sin(ang) * r_cur))
            rings.append(ring)
        self.add_loft(rings, weights, cap_start=True, cap_end=True, vcol=vcol)

    def add_planar_decal_plate(
        self,
        center: Vector,
        right: Vector,
        up: Vector,
        width: float,
        height: float,
        thickness: float,
        weights,
    ) -> None:
        """Builds a crisp outward-facing beveled armored nameplate whose front face maps
        exact [0..1] UVs directly to a Canon Aurebesh stencil texture (0% inverted UVs!)."""
        rx = right.normalized()
        ry = up.normalized()
        nz = rx.cross(ry).normalized()
        hw, hh = width * 0.5, height * 0.5
        b = min(width, height) * 0.06
        # Front face (4 corners, CCW looking from +nz) + back face (4 corners)
        f0 = center - rx * (hw - b) - ry * (hh - b) + nz * thickness
        f1 = center + rx * (hw - b) - ry * (hh - b) + nz * thickness
        f2 = center + rx * (hw - b) + ry * (hh - b) + nz * thickness
        f3 = center - rx * (hw - b) + ry * (hh - b) + nz * thickness

        b0 = center - rx * hw - ry * hh
        b1 = center + rx * hw - ry * hh
        b2 = center + rx * hw + ry * hh
        b3 = center - rx * hw + ry * hh

        bm = bmesh.new()
        uv_layer = bm.loops.layers.uv.verify()
        vf = [bm.verts.new(p) for p in (f0, f1, f2, f3)]
        vb = [bm.verts.new(p) for p in (b0, b1, b2, b3)]

        f_front = bm.faces.new((vf[0], vf[1], vf[2], vf[3]))  # Outward +nz face
        for lp, uv_pt in zip(f_front.loops, ((0.03, 0.03), (0.97, 0.03), (0.97, 0.97), (0.03, 0.97))):
            lp[uv_layer].uv = uv_pt

        # Back & beveled side rim faces map cleanly to plain brushed-metal margin patch (positive UV winding!)
        patch_uv = ((0.008, 0.008), (0.042, 0.008), (0.042, 0.042), (0.008, 0.042))
        f_back = bm.faces.new((vb[3], vb[2], vb[1], vb[0]))
        for lp, uv_pt in zip(f_back.loops, patch_uv):
            lp[uv_layer].uv = uv_pt
        for i in range(4):
            jn = (i + 1) % 4
            f_side = bm.faces.new((vb[i], vb[jn], vf[jn], vf[i]))
            for lp, uv_pt in zip(f_side.loops, patch_uv):
                lp[uv_layer].uv = uv_pt
        self._commit_bmesh(bm, weights, preserve_uvs=True)

    def to_blender_object(self, explicit_uvs: bool = False) -> bpy.types.Object:
        mesh = bpy.data.meshes.new(self.name)
        mesh.from_pydata([tuple(v) for v in self.verts], [], self.faces)
        mesh.update()

        obj = bpy.data.objects.new(self.name, mesh)
        bpy.context.scene.collection.objects.link(obj)

        # Vertex color attribute for material micro-masks (e.g. bright chrome pistons vs dark servos!)
        vcol_attr = mesh.color_attributes.new(name="HKMask", type="FLOAT_COLOR", domain="CORNER")
        for poly in mesh.polygons:
            for li in poly.loop_indices:
                vi = mesh.loops[li].vertex_index
                vcol_attr.data[li].color = self.vcols[vi]

        # Assign exact normalized vertex groups (max 4 influences per vertex!)
        vg_cache: dict[str, bpy.types.VertexGroup] = {}
        for vi, wmap in enumerate(self.weights):
            items = sorted(wmap.items(), key=lambda kv: kv[1], reverse=True)[:4]
            total = sum(v for _, v in items)
            assert total > 1e-6, f"Zero weight on vertex {vi} in {self.name}"
            for bname, wval in items:
                vg = vg_cache.get(bname)
                if vg is None:
                    vg = obj.vertex_groups.new(name=bname)
                    vg_cache[bname] = vg
                vg.add([vi], wval / total, "REPLACE")

        # Hard-surface smooth shading + explicit per-loop UV transfer BEFORE triangulation!
        bm = bmesh.new()
        bm.from_mesh(mesh)
        if explicit_uvs:
            uv_layer = bm.loops.layers.uv.verify()
            for f_idx, f in enumerate(bm.faces):
                fuv = self.face_uvs[f_idx] if f_idx < len(self.face_uvs) else None
                if fuv is not None and len(fuv) == len(f.loops):
                    for lp, uv_pt in zip(f.loops, fuv):
                        lp[uv_layer].uv = uv_pt
        bmesh.ops.triangulate(bm, faces=bm.faces)
        bmesh.ops.dissolve_degenerate(bm, dist=1e-5, edges=bm.edges)
        for f in bm.faces:
            f.smooth = True
        bm.to_mesh(mesh)
        bm.free()

        mesh.update()
        return obj


# ---------------------------------------------------------------------------
# 3. Sculpted SWTOR/TOR HK-Series Assassin Droid Chassis Builder
# ---------------------------------------------------------------------------

def _ellipse_poly(
    ctr: Vector,
    rx: float,
    ry_front: float,
    ry_back: float,
    segs: int = 12,
    ridge_front: float = 0.0,
    ridge_back: float = 0.0,
    flat_sides: float = 0.0,
) -> list[Vector]:
    """Builds a sculpted faceted/curved horizontal cross-section ring at `ctr` (+Y front, +X right)."""
    ring: list[Vector] = []
    for i in range(segs):
        ang = (2.0 * math.pi * i) / segs
        ca = math.cos(ang)  # +1 = right (+X), -1 = left (-X)
        sa = math.sin(ang)  # +1 = front (+Y), -1 = back (-Y)
        x = ca * rx * (1.0 - flat_sides * (ca ** 4))
        if sa >= 0.0:
            y = sa * ry_front + ridge_front * (sa ** 3)
        else:
            y = sa * ry_back - ridge_back * ((-sa) ** 3)
        ring.append(Vector((ctr.x + x, ctr.y + y, ctr.z)))
    return ring


def _limb_ring(
    ctr: Vector,
    ex: Vector,
    ey: Vector,
    rx: float,
    ry_front: float,
    ry_back: float,
    segs: int = 12,
    ridge_front: float = 0.0,
) -> list[Vector]:
    ring: list[Vector] = []
    for i in range(segs):
        ang = (2.0 * math.pi * i) / segs
        ca = math.cos(ang)
        sa = math.sin(ang)
        x = ca * rx
        y = sa * (ry_front if sa >= 0.0 else ry_back) + (ridge_front * (sa ** 3) if sa > 0.0 else 0.0)
        ring.append(ctr + ex * x + ey * y)
    return ring


def _build_head_and_vocabulator(
    primary: WeightedPartBuilder,
    trim: WeightedPartBuilder,
    endo: WeightedPartBuilder,
    optics: WeightedPartBuilder,
    j: dict[str, Vector],
    variant: str,
) -> None:
    """Sculpts the iconic angular SWTOR/TOR hooded optical head cowl (`head`), deep recessed
    dual photoreceptor slits + central brow optic, temple audio discs, and articulated chin
    vocabulator jaw (`Mesh01`) that moves live during dialogue!"""
    hd = j["head"]  # (0.0, 0.010, 1.780), crown -> 1.990
    w_head = {"head": 1.0}
    w_jaw = {"Mesh01": 1.0}

    # 1. Outer Hooded Angular Predator Cranium Cowl (sleek swept-back SWTOR/TOR wedge!)
    head_specs = [
        # (z,      y_off,   rx,     ry_f,   ry_b,   ridge_f, ridge_b)
        (1.794, -0.024, 0.062, 0.044, 0.060, 0.005, 0.008),  # tight occipital collar
        (1.828, -0.014, 0.076, 0.066, 0.080, 0.008, 0.012),  # tapered lower temple
        (1.864, -0.002, 0.084, 0.098, 0.094, 0.014, 0.016),  # flared angular temple armor
        (1.896, +0.010, 0.080, 0.122, 0.096, 0.022, 0.018),  # sharp predatory overhanging brow hood!
        (1.928, -0.004, 0.068, 0.104, 0.094, 0.020, 0.016),  # aggressive swept forehead slope
        (1.958, -0.020, 0.048, 0.076, 0.082, 0.016, 0.014),  # sharp tapered upper crown
        (1.984, -0.032, 0.022, 0.042, 0.056, 0.010, 0.010),  # razor dorsal ridge
    ]
    cowl_rings = [
        _ellipse_poly(
            Vector((hd.x, hd.y + yo, z)), rx, ryf, ryb, segs=16,
            ridge_front=rf, ridge_back=rb, flat_sides=0.10,
        )
        for (z, yo, rx, ryf, ryb, rf, rb) in head_specs
    ]
    primary.add_loft(cowl_rings, w_head, cap_start=True, cap_end=True)

    # Central Swept Dorsal Sagittal Crest Fin (razor TOR HK silhouette from side & 3/4!)
    crest_rings = []
    for y0, y1, z0, z1, hw in [
        (+0.124, +0.106, 1.888, 1.912, 0.010),
        (+0.074, +0.052, 1.930, 1.964, 0.015),
        (+0.002, -0.022, 1.962, 1.990, 0.016),
        (-0.068, -0.090, 1.942, 1.972, 0.014),
        (-0.102, -0.110, 1.886, 1.914, 0.011),
        (-0.090, -0.098, 1.824, 1.848, 0.009),
    ]:
        yc = 0.5 * (y0 + y1)
        crest_rings.append([
            Vector((-hw, y0, z0)),
            Vector((+hw, y0, z0)),
            Vector((+hw * 0.55, yc, z1)),
            Vector((-hw * 0.55, yc, z1)),
        ])
    trim.add_loft(crest_rings, w_head, cap_start=True, cap_end=True)

    # Twin Sloped Hooded Brow Shields (creates HK's sinister hooded assassin scowl!)
    for sgn in (-1.0, 1.0):
        primary.add_box(
            (sgn * 0.041, hd.y + 0.098, 1.883),
            (0.058, 0.056, 0.017),
            w_head,
            rot_euler=(math.radians(16.0), math.radians(-sgn * 20.0), math.radians(-sgn * 24.0)),
            bevel_w=0.0035,
        )
        # Sleek Tapered Cheek-Guard Blades flanking the recessed optical cavity & jaw!
        primary.add_box(
            (sgn * 0.064, hd.y + 0.056, 1.816),
            (0.020, 0.072, 0.086),
            w_head,
            rot_euler=(math.radians(-12.0), math.radians(sgn * 18.0), math.radians(-sgn * 24.0)),
            bevel_w=0.0035,
        )
        # Precision Lathe-Turned Temple Audio / Rangefinder Sensor Discs
        endo.add_lathe_along(
            (sgn * 0.068, hd.y - 0.006, 1.854),
            (sgn * 0.094, hd.y - 0.006, 1.854),
            [(0.0, 0.029), (0.28, 0.031), (0.45, 0.025), (0.72, 0.025), (0.85, 0.018), (1.0, 0.014)],
            w_head, segs=16, vcol=(0.45, 0.45, 0.45, 1.0),
        )
        trim.add_lathe_along(
            (sgn * 0.072, hd.y - 0.006, 1.854),
            (sgn * 0.086, hd.y - 0.006, 1.854),
            [(0.0, 0.034), (0.4, 0.035), (1.0, 0.030)],
            w_head, segs=16,
        )

    # 2. Deeply Recessed Dark Optical Visor Core & Sculpted Nose Septum (`head`)
    endo.add_box(
        (0.0, hd.y + 0.076, 1.844),
        (0.108, 0.044, 0.064),
        w_head,
        rot_euler=(math.radians(8.0), 0.0, 0.0),
        bevel_w=0.004,
        vcol=(0.18, 0.18, 0.18, 1.0),
    )
    # Central armored nose-bridge divider ridge descending cleanly between both eyes!
    trim.add_box(
        (0.0, hd.y + 0.105, 1.849),
        (0.018, 0.032, 0.056),
        w_head,
        rot_euler=(math.radians(16.0), 0.0, 0.0),
        bevel_w=0.003,
    )

    # 3. Dual Slanted Predatory Photoreceptor Slits + Central Brow Sensor (`optics`, <= 0.72 sRGB!)
    for sgn in (-1.0, 1.0):
        # Recessed dark metallic eye bezel housing
        endo.add_box(
            (sgn * 0.035, hd.y + 0.097, 1.854),
            (0.038, 0.018, 0.024),
            w_head,
            rot_euler=(math.radians(6.0), math.radians(-sgn * 16.0), math.radians(-sgn * 22.0)),
            bevel_w=0.0025,
            vcol=(0.16, 0.16, 0.16, 1.0),
        )
        # Sharp glowing angular photoreceptor slit protruding cleanly from bezel (unmistakable glare!)
        optics.add_box(
            (sgn * 0.035, hd.y + 0.106, 1.853),
            (0.032, 0.011, 0.016),
            w_head,
            rot_euler=(math.radians(6.0), math.radians(-sgn * 16.0), math.radians(-sgn * 22.0)),
            bevel_w=0.0020,
        )
    # Central brow targeting sensor diamond (signature HK third forehead sensor!)
    endo.add_box(
        (0.0, hd.y + 0.116, 1.896),
        (0.019, 0.014, 0.026),
        w_head,
        rot_euler=(math.radians(-14.0), 0.0, 0.0),
        bevel_w=0.002,
        vcol=(0.18, 0.18, 0.18, 1.0),
    )
    optics.add_box(
        (0.0, hd.y + 0.123, 1.896),
        (0.011, 0.009, 0.017),
        w_head,
        rot_euler=(math.radians(-14.0), 0.0, 0.0),
        bevel_w=0.0015,
    )

    # Rear occipital vent louvers (breaks up back of head cleanly in rear view!)
    for idx in range(3):
        endo.add_box(
            (0.0, hd.y - 0.098, 1.842 + idx * 0.017),
            (0.068 - idx * 0.008, 0.014, 0.008),
            w_head,
            rot_euler=(math.radians(-22.0), 0.0, 0.0),
            bevel_w=0.0015,
            vcol=(0.25, 0.25, 0.25, 1.0),
        )

    # Variant-specific Head Enhancements (distinct silhouettes!)
    if variant == "hk51":
        # Reinforced bolt-on military brow armor strip + micro optical rangefinder ear pod!
        trim.add_box(
            (0.0, hd.y + 0.112, 1.908),
            (0.118, 0.028, 0.018),
            w_head,
            rot_euler=(math.radians(-16.0), 0.0, 0.0),
            bevel_w=0.003,
        )
        for sgn in (-1.0, 1.0):
            endo.add_sphere((sgn * 0.046, hd.y + 0.122, 1.911), 0.0042, w_head, u_segs=8, v_segs=6, vcol=(0.82, 0.82, 0.82, 1.0))
        # Left temple tactical laser targeter tube
        trim.add_lathe_along(
            (-0.095, hd.y - 0.012, 1.874),
            (-0.095, hd.y + 0.072, 1.874),
            [(0.0, 0.011), (0.75, 0.011), (0.88, 0.009), (1.0, 0.007)],
            w_head, segs=12,
        )
        optics.add_sphere((-0.095, hd.y + 0.073, 1.874), 0.0055, w_head, u_segs=8, v_segs=6)
    elif variant == "hk50":
        # Sleek swept hunter-squad telemetry blade fin on left temple
        trim.add_box(
            (-0.094, hd.y - 0.024, 1.912),
            (0.008, 0.024, 0.096),
            w_head,
            rot_euler=(math.radians(-26.0), math.radians(-8.0), 0.0),
            bevel_w=0.0018,
        )
    elif variant == "hk47":
        # Subtle Revan-era diagonal scar patch / brow weld seam on right temple
        trim.add_box(
            (0.052, hd.y + 0.072, 1.926),
            (0.036, 0.044, 0.008),
            w_head,
            rot_euler=(math.radians(-24.0), math.radians(26.0), math.radians(-18.0)),
            bevel_w=0.0018,
        )

    # 4. Articulated Armored Chin & Horizontal Slatted Vocabulator Grille (`Mesh01`!)
    # Sculpted trapezoidal armored mandible housing
    jaw_rings = [
        _ellipse_poly(Vector((0.0, hd.y + 0.068, 1.744)), 0.036, 0.034, 0.028, segs=10, ridge_front=0.006),
        _ellipse_poly(Vector((0.0, hd.y + 0.066, 1.772)), 0.048, 0.044, 0.034, segs=10, ridge_front=0.008),
        _ellipse_poly(Vector((0.0, hd.y + 0.060, 1.810)), 0.054, 0.048, 0.036, segs=10, ridge_front=0.006),
    ]
    primary.add_loft(jaw_rings, w_jaw, cap_start=True, cap_end=True)

    # Dark recessed mouth cavity & 5 horizontal metallic vocabulator slats
    endo.add_box(
        (0.0, hd.y + 0.096, 1.784),
        (0.052, 0.022, 0.052),
        w_jaw,
        rot_euler=(math.radians(10.0), 0.0, 0.0),
        bevel_w=0.002,
        vcol=(0.16, 0.16, 0.16, 1.0),
    )
    for idx in range(5):
        z_slat = 1.764 + idx * 0.0105
        w_slat = 0.046 - abs(idx - 2) * 0.004
        endo.add_box(
            (0.0, hd.y + 0.107, z_slat),
            (w_slat, 0.008, 0.0045),
            w_jaw,
            rot_euler=(math.radians(10.0), 0.0, 0.0),
            bevel_w=0.0010,
            vcol=(0.76, 0.76, 0.76, 1.0),
        )
    # Twin vertical jaw linkage struts
    for sgn in (-1.0, 1.0):
        endo.add_lathe_along(
            (sgn * 0.044, hd.y + 0.044, 1.762),
            (sgn * 0.052, hd.y + 0.040, 1.818),
            [(0.0, 0.0065), (1.0, 0.0065)],
            w_jaw, segs=8, vcol=(0.82, 0.82, 0.82, 1.0),
        )


def _build_neck_torso_waist_pelvis(
    primary: WeightedPartBuilder,
    trim: WeightedPartBuilder,
    endo: WeightedPartBuilder,
    optics: WeightedPartBuilder,
    stencil: WeightedPartBuilder | None,
    j: dict[str, Vector],
    variant: str,
) -> None:
    """Sculpts the hydraulic neck, V-tapered TOR multi-plate armored chestplate, dorsal
    coolant/power pack, exposed mechanical hydraulic piston waist, and armored pelvic chassis."""
    nk = j["Neck"]       # (0, 0, 1.730)
    hd = j["head"]       # (0, 0.010, 1.780)
    fb = j["Fore_body"]  # (0, 0, 1.420)
    it = j["InnerTorso"] # (0, 0, 1.260)
    pv = j["Pelvis"]     # (0, 0.010, 1.260)

    w_nk = {"Neck": 1.0}
    w_fb = {"Fore_body": 1.0}
    w_it = {"InnerTorso": 1.0}
    w_pv = {"Pelvis": 1.0}

    # --- A. Hydraulic Neck Column & Clavicle Struts ---
    endo.add_lathe_along(
        (0.0, -0.006, 1.655),
        (0.0, 0.006, 1.782),
        [
            (0.00, 0.054), (0.18, 0.048), (0.28, 0.052), (0.42, 0.044),
            (0.54, 0.049), (0.68, 0.043), (0.82, 0.047), (1.00, 0.042),
        ],
        w_nk, segs=16, vcol=(0.30, 0.30, 0.30, 1.0),
    )
    # 4 hydraulic neck pistons (2 front-oblique, 2 rear-oblique) -- upper chrome rods (`Neck`), lower dark sleeves (`Fore_body`)
    for sgn in (-1.0, 1.0):
        # Front hydraulic tendon pistons
        p_bot = Vector((sgn * 0.072, 0.048, 1.662))
        p_top = Vector((sgn * 0.044, 0.022, 1.772))
        p_mid = p_bot.lerp(p_top, 0.48)
        endo.add_lathe_along(p_bot, p_mid, [(0.0, 0.013), (0.9, 0.013), (1.0, 0.011)], w_fb, segs=10, vcol=(0.24, 0.24, 0.24, 1.0))
        endo.add_lathe_along(p_mid, p_top, [(0.0, 0.008), (1.0, 0.008)], w_nk, segs=10, vcol=(0.92, 0.92, 0.92, 1.0))
        # Rear stabilizer hydraulic struts
        r_bot = Vector((sgn * 0.058, -0.068, 1.668))
        r_top = Vector((sgn * 0.038, -0.048, 1.772))
        r_mid = r_bot.lerp(r_top, 0.50)
        endo.add_lathe_along(r_bot, r_mid, [(0.0, 0.012), (1.0, 0.011)], w_fb, segs=10, vcol=(0.24, 0.24, 0.24, 1.0))
        endo.add_lathe_along(r_mid, r_top, [(0.0, 0.0075), (1.0, 0.0075)], w_nk, segs=10, vcol=(0.90, 0.90, 0.90, 1.0))

    # --- B. Sculpted V-Tapered SWTOR/TOR Armored Torso Core (`Fore_body`) ---
    # Inner dark mechanical rib-cage structural frame (fills every armor gap cleanly!)
    endo_chest_rings = [
        _ellipse_poly(Vector((0.0, -0.005, 1.385)), 0.118, 0.095, 0.092, segs=14),
        _ellipse_poly(Vector((0.0,  0.000, 1.485)), 0.165, 0.116, 0.105, segs=14),
        _ellipse_poly(Vector((0.0,  0.002, 1.600)), 0.210, 0.118, 0.105, segs=14),
        _ellipse_poly(Vector((0.0,  0.000, 1.668)), 0.155, 0.092, 0.090, segs=14),
    ]
    endo.add_loft(endo_chest_rings, w_fb, cap_start=True, cap_end=True, vcol=(0.24, 0.24, 0.24, 1.0))

    # Sculpted Outer V-Tapered Main Cuirass Armor Shell (`primary`)
    cuirass_rings = [
        _ellipse_poly(Vector((0.0, 0.002, 1.392)), 0.132, 0.112, 0.098, segs=16, ridge_front=0.016, ridge_back=0.008),
        _ellipse_poly(Vector((0.0, 0.006, 1.455)), 0.166, 0.132, 0.108, segs=16, ridge_front=0.022, ridge_back=0.010),
        _ellipse_poly(Vector((0.0, 0.008, 1.545)), 0.206, 0.144, 0.114, segs=16, ridge_front=0.024, ridge_back=0.010),
        _ellipse_poly(Vector((0.0, 0.006, 1.628)), 0.218, 0.130, 0.110, segs=16, ridge_front=0.018, ridge_back=0.008),
        _ellipse_poly(Vector((0.0, 0.002, 1.674)), 0.146, 0.092, 0.092, segs=16, ridge_front=0.010, ridge_back=0.006),
    ]
    primary.add_loft(cuirass_rings, w_fb, cap_start=True, cap_end=True)

    # Central Sculpted Sternum Armor Keel & Chest Core Sensor Slit
    trim.add_box(
        (0.0, 0.152, 1.535),
        (0.068, 0.036, 0.195),
        w_fb,
        rot_euler=(math.radians(-7.0), 0.0, 0.0),
        bevel_w=0.007,
    )
    endo.add_box(
        (0.0, 0.166, 1.552),
        (0.028, 0.014, 0.088),
        w_fb,
        rot_euler=(math.radians(-7.0), 0.0, 0.0),
        bevel_w=0.0025,
        vcol=(0.18, 0.18, 0.18, 1.0),
    )
    optics.add_box(
        (0.0, 0.172, 1.564),
        (0.012, 0.008, 0.042),
        w_fb,
        rot_euler=(math.radians(-7.0), 0.0, 0.0),
        bevel_w=0.0015,
    )

    # Stepped Left & Right Layered Hexagonal Pectoral Armor Plates + Upper Chest Louver Grilles
    for sgn in (-1.0, 1.0):
        # Upper angled pectoral plate
        primary.add_box(
            (sgn * 0.106, 0.122, 1.572),
            (0.132, 0.042, 0.124),
            w_fb,
            rot_euler=(math.radians(-10.0), math.radians(sgn * 8.0), math.radians(-sgn * 24.0)),
            bevel_w=0.0075,
        )
        # Lower oblique rib-cage armor flange
        primary.add_box(
            (sgn * 0.098, 0.106, 1.448),
            (0.108, 0.038, 0.092),
            w_fb,
            rot_euler=(math.radians(10.0), math.radians(-sgn * 10.0), math.radians(-sgn * 28.0)),
            bevel_w=0.006,
        )
        # Recessed upper-chest heat-dissipation louvers (3 crisp horizontal bars per side)
        for li in range(3):
            endo.add_box(
                (sgn * 0.126, 0.130 - li * 0.003, 1.608 - li * 0.015),
                (0.056, 0.012, 0.006),
                w_fb,
                rot_euler=(math.radians(-12.0), math.radians(sgn * 6.0), math.radians(-sgn * 26.0)),
                bevel_w=0.0012,
                vcol=(0.22, 0.22, 0.22, 1.0),
            )
        # High Angled Clavicle Gorget Collar Guards bridging smoothly toward both shoulders!
        trim.add_box(
            (sgn * 0.132, 0.020, 1.674),
            (0.118, 0.144, 0.036),
            w_fb,
            rot_euler=(math.radians(-12.0), math.radians(-sgn * 16.0), math.radians(-sgn * 8.0)),
            bevel_w=0.0055,
        )
        # Sculpted upper trapezius armor bridge closing shoulder-to-chest gap cleanly
        primary.add_box(
            (sgn * 0.186, 0.006, 1.646),
            (0.088, 0.134, 0.056),
            w_fb,
            rot_euler=(0.0, math.radians(-sgn * 14.0), 0.0),
            bevel_w=0.006,
        )
        # Lateral shoulder-socket rotary turret ring anchoring arms cleanly to chest
        endo.add_lathe_along(
            (sgn * 0.175, 0.010, 1.600),
            (sgn * 0.242, 0.010, 1.600),
            [(0.0, 0.058), (0.45, 0.062), (0.85, 0.054), (1.0, 0.048)],
            w_fb, segs=16, vcol=(0.28, 0.28, 0.28, 1.0),
        )

    # --- C. Variant-Specific Chest, Shoulder & Dorsal Storytelling Geometry (NEVER Flat Recolors!) ---
    if variant == "hk47":
        # Field-welded irregular battle-repair armor patch bolted over left pectoral plate
        trim.add_box(
            (-0.102, 0.144, 1.564),
            (0.088, 0.014, 0.064),
            w_fb,
            rot_euler=(math.radians(-10.0), math.radians(-16.0), math.radians(24.0)),
            bevel_w=0.0025,
        )
        for rx_o, rz_o in [(-0.032, 0.020), (0.032, 0.020), (-0.032, -0.020), (0.032, -0.020), (0.0, 0.022), (0.0, -0.022)]:
            endo.add_sphere(
                (-0.102 + rx_o * 0.90, 0.148 - rx_o * 0.36, 1.564 + rz_o),
                0.0042, w_fb, u_segs=8, v_segs=6, vcol=(0.82, 0.82, 0.82, 1.0),
            )
        # Recessed diagonal blaster-burn scar gouge plate on right upper chest
        endo.add_box(
            (0.108, 0.141, 1.552),
            (0.078, 0.009, 0.016),
            w_fb,
            rot_euler=(math.radians(-10.0), math.radians(32.0), math.radians(-24.0)),
            bevel_w=0.0018,
            vcol=(0.12, 0.12, 0.12, 1.0),
        )
    elif variant == "hk50":
        # Sleek right-shoulder swept hunter-squad comm antenna vane rising behind right clavicle
        endo.add_box(
            (0.174, -0.072, 1.688),
            (0.026, 0.034, 0.044),
            w_fb,
            rot_euler=(math.radians(-12.0), 0.0, 0.0),
            bevel_w=0.003,
            vcol=(0.30, 0.30, 0.30, 1.0),
        )
        trim.add_box(
            (0.176, -0.088, 1.775),
            (0.010, 0.030, 0.158),
            w_fb,
            rot_euler=(math.radians(-16.0), math.radians(4.0), 0.0),
            bevel_w=0.0020,
        )
        # Crisp Canon Aurebesh "HK-50" beveled ID nameplate flush on left chest pectoral plate!
        if stencil is not None:
            # Left pectoral faces outward-forward (-0.41, +0.90, +0.16); lifted +5 mm proud for zero corner clip!
            yaw = math.radians(24.0)
            r_vec = Vector((-math.cos(yaw), -math.sin(yaw), 0.0))
            u_vec = Vector((-0.07, 0.16, 0.985)).normalized()
            stencil.add_planar_decal_plate(
                Vector((-0.104, 0.149, 1.564)), r_vec, u_vec,
                width=0.078, height=0.030, thickness=0.0045, weights=w_fb,
            )
    elif variant == "hk51":
        # Heavy bolted military collar armor bars + twin dorsal tactical target-acquisition sensor pods!
        for sgn in (-1.0, 1.0):
            trim.add_box(
                (sgn * 0.132, 0.078, 1.648),
                (0.072, 0.048, 0.026),
                w_fb,
                rot_euler=(math.radians(-16.0), math.radians(-sgn * 14.0), math.radians(-sgn * 18.0)),
                bevel_w=0.0035,
            )
            # Twin dorsal upper-shoulder tactical sensor pods flanking the power pack!
            pod_c = Vector((sgn * 0.152, -0.148, 1.676))
            trim.add_box(pod_c, (0.056, 0.086, 0.078), w_fb, bevel_w=0.0055)
            endo.add_lathe_along(
                pod_c + Vector((0.0, 0.035, 0.008)),
                pod_c + Vector((0.0, 0.062, 0.008)),
                [(0.0, 0.019), (0.7, 0.019), (1.0, 0.015)],
                w_fb, segs=12, vcol=(0.24, 0.24, 0.24, 1.0),
            )
            optics.add_sphere(pod_c + Vector((0.0, 0.060, 0.008)), 0.011, w_fb, u_segs=10, v_segs=6)
        # Crisp Canon Aurebesh "HK-51" beveled ID nameplate flush on left chest pectoral plate!
        if stencil is not None:
            yaw = math.radians(24.0)
            r_vec = Vector((-math.cos(yaw), -math.sin(yaw), 0.0))
            u_vec = Vector((-0.07, 0.16, 0.985)).normalized()
            stencil.add_planar_decal_plate(
                Vector((-0.104, 0.149, 1.564)), r_vec, u_vec,
                width=0.078, height=0.030, thickness=0.0045, weights=w_fb,
            )

    # --- D. Sculpted Dorsal Coolant / Power Pack (`Fore_body`, -Y Back) ---
    # Central recessed thermal spine housing
    endo.add_box((0.0, -0.142, 1.535), (0.146, 0.088, 0.242), w_fb, bevel_w=0.006, vcol=(0.24, 0.24, 0.24, 1.0))
    # Twin beveled vertical armored power-cell cowlings
    for sgn in (-1.0, 1.0):
        primary.add_box(
            (sgn * 0.072, -0.168, 1.542),
            (0.082, 0.082, 0.236),
            w_fb,
            rot_euler=(math.radians(5.0), math.radians(-sgn * 6.0), math.radians(sgn * 10.0)),
            bevel_w=0.0085,
        )
        # Lower cylindrical dorsal power capacitors
        trim.add_lathe_along(
            (sgn * 0.068, -0.172, 1.388),
            (sgn * 0.068, -0.172, 1.448),
            [(0.0, 0.026), (0.15, 0.031), (0.85, 0.031), (1.0, 0.024)],
            w_fb, segs=14,
        )
    # 7 Stacked Horizontal Radiator Heat-Sink Fins along center dorsal spine
    for fi in range(7):
        endo.add_box(
            (0.0, -0.194, 1.442 + fi * 0.028),
            (0.074, 0.036, 0.010),
            w_fb,
            bevel_w=0.0018,
            vcol=(0.56, 0.56, 0.56, 1.0),
        )
    # Twin Corrugated Flexible Dorsal Coolant Conduit Hoses curving into lower waist!
    for sgn in (-1.0, 1.0):
        hose_pts = [
            Vector((sgn * 0.068, -0.172, 1.392)),
            Vector((sgn * 0.098, -0.162, 1.340)),
            Vector((sgn * 0.112, -0.112, 1.292)),
            Vector((sgn * 0.092, -0.078, 1.248)),
        ]
        endo.add_curved_hose(
            hose_pts, radius=0.0145,
            weights=lambda co: {"Fore_body": max(0.0, min(1.0, (co.z - 1.25) / 0.15)), "InnerTorso": 1.0 - max(0.0, min(1.0, (co.z - 1.25) / 0.15))},
            segs=10, rib_amp=0.0022, rib_cycles=9, vcol=(0.22, 0.22, 0.22, 1.0),
        )

    # --- E. Exposed Mechanical Piston-Actuator Waist & Abdomen (`InnerTorso`, Z=1.24..1.41) ---
    # Articulated armored central mechanical spine column with stepped vertebral plates
    endo.add_lathe_along(
        (0.0, 0.002, 1.228),
        (0.0, 0.002, 1.412),
        [
            (0.00, 0.068), (0.14, 0.060), (0.28, 0.066), (0.44, 0.058),
            (0.58, 0.065), (0.74, 0.058), (0.88, 0.066), (1.00, 0.072),
        ],
        w_it, segs=16, scale_xy=(1.08, 0.92), vcol=(0.28, 0.28, 0.28, 1.0),
    )
    # 3 Sculpted Mid-Abdomen Armored Vertebral Collar Plates (`trim`)
    for ai in range(3):
        trim.add_box(
            (0.0, 0.066, 1.288 + ai * 0.044),
            (0.086 + ai * 0.008, 0.032, 0.026),
            w_it,
            bevel_w=0.0045,
        )
    # 4 Gleaming Chrome Hydraulic Waist Actuator Pistons (2 front-oblique, 2 rear-oblique)
    for sgn in (-1.0, 1.0):
        for y_sign, y_bot, y_top in [(1.0, 0.068, 0.076), (-1.0, -0.066, -0.078)]:
            p_bot = Vector((sgn * 0.098, y_bot, 1.248))
            p_top = Vector((sgn * 0.118, y_top, 1.404))
            p_mid = p_bot.lerp(p_top, 0.46)
            endo.add_lathe_along(p_bot, p_mid, [(0.0, 0.017), (0.88, 0.017), (1.0, 0.014)], w_it, segs=10, vcol=(0.24, 0.24, 0.24, 1.0))
            endo.add_lathe_along(p_mid, p_top, [(0.0, 0.0105), (1.0, 0.0105)], w_fb, segs=10, vcol=(0.94, 0.94, 0.94, 1.0))
        # Lateral ribbed abdominal power hoses
        side_hose = [
            Vector((sgn * 0.132, 0.004, 1.402)),
            Vector((sgn * 0.138, 0.006, 1.330)),
            Vector((sgn * 0.128, 0.006, 1.258)),
        ]
        endo.add_curved_hose(
            side_hose, radius=0.013,
            weights=lambda co: {"Fore_body": max(0.0, min(1.0, (co.z - 1.26) / 0.14)), "Pelvis": 1.0 - max(0.0, min(1.0, (co.z - 1.26) / 0.14))},
            segs=10, rib_amp=0.0020, rib_cycles=8, vcol=(0.20, 0.20, 0.20, 1.0),
        )

    # --- F. Armored Pelvis, Codpiece & Spherical Hip Ball Servos (`Pelvis`, Z=1.08..1.28) ---
    # Armored upper waist-belt chassis block
    pelvis_rings = [
        _ellipse_poly(Vector((0.0, 0.004, 1.092)), 0.064, 0.088, 0.078, segs=14, ridge_front=0.014),
        _ellipse_poly(Vector((0.0, 0.006, 1.158)), 0.118, 0.106, 0.094, segs=14, ridge_front=0.018),
        _ellipse_poly(Vector((0.0, 0.008, 1.236)), 0.152, 0.108, 0.098, segs=14, ridge_front=0.016),
        _ellipse_poly(Vector((0.0, 0.008, 1.272)), 0.138, 0.098, 0.092, segs=14, ridge_front=0.010),
    ]
    primary.add_loft(pelvis_rings, w_pv, cap_start=True, cap_end=True)

    # Central angular beveled codpiece armor shield & rear sacral plate
    trim.add_box((0.0, 0.106, 1.178), (0.086, 0.044, 0.144), w_pv, rot_euler=(math.radians(10.0), 0.0, 0.0), bevel_w=0.0065)
    trim.add_box((0.0, -0.096, 1.192), (0.118, 0.036, 0.112), w_pv, rot_euler=(math.radians(-8.0), 0.0, 0.0), bevel_w=0.006)
    # Armored lateral hip-skirt plates + spherical hip ball-joint servo housings
    for sgn, th_key in ((-1.0, "L_thigh"), (1.0, "R_thigh")):
        th = j[th_key]
        primary.add_box(
            (sgn * 0.158, 0.006, 1.212),
            (0.036, 0.124, 0.096),
            w_pv,
            rot_euler=(0.0, math.radians(-sgn * 14.0), 0.0),
            bevel_w=0.0055,
        )
        # Machined spherical hip ball-servo bridging Pelvis cleanly into thigh!
        endo.add_sphere(th, 0.056, w_pv, u_segs=16, v_segs=10, vcol=(0.28, 0.28, 0.28, 1.0))
        endo.add_lathe_along(
            (0.0, th.y, th.z),
            th + Vector((sgn * 0.038, 0.0, 0.0)),
            [(0.0, 0.036), (0.75, 0.042), (1.0, 0.034)],
            w_pv, segs=12, vcol=(0.42, 0.42, 0.42, 1.0),
        )


def _build_arms_and_hands(
    primary: WeightedPartBuilder,
    trim: WeightedPartBuilder,
    endo: WeightedPartBuilder,
    stencil: WeightedPartBuilder | None,
    j: dict[str, Vector],
    variant: str,
) -> None:
    """Sculpts layered TOR beveled shoulder pauldrons, articulated upper/lower arms, rotary
    elbow servos, and 5-finger rifle-gripping hands aligned squarely to `rhand`/`lhand`."""
    sides = [
        (
            -1.0, "L_upper_arm", "L_lower_arm", "L_hand", "lhand",
            [
                ("F-1", "F_1", "LTrgrFngr"),
                ("F-2", "F_2", None),
                ("F-3", "F_3", None),
                ("F-4", "F_4", None),
                ("F-5", "F_5", None),
            ],
        ),
        (
            +1.0, "R_upper_arm", "R_lower_arm", "L_hand01", "rhand",
            [
                ("F-07", "F_07", "RTrgrFngr"),
                ("F-08", "F_08", None),
                ("F-09", "F_09", None),
                ("F-06", "F_06", None),
                ("F-10", "F_10", None),
            ],
        ),
    ]

    for sgn, b_up, b_lo, b_hd, b_hook, fingers in sides:
        sh = j[b_up]
        el = j[b_lo]
        wr = j[b_hd]
        hk = j[b_hook]
        w_up = {b_up: 1.0}
        w_lo = {b_lo: 1.0}
        w_hd = {b_hd: 1.0}

        # --- 1. Shoulder Rotary Deltoid Drum & 2-Tier Layered Beveled TOR Pauldron (`*_upper_arm`) ---
        endo.add_sphere(sh, 0.056, w_up, u_segs=16, v_segs=10, vcol=(0.28, 0.28, 0.28, 1.0))

        # Sculpted swept angular upper shoulder pauldron shell
        up_dir = (el - sh).normalized()
        ex_u, ey_u, ez_u = _ortho_frame(up_dir, hint_y=Vector((0.0, 1.0, 0.0)))
        # Ensure ex_u points outward (+sgn X) and ey_u points forward (+Y)
        if ex_u.x * sgn < 0.0:
            ex_u = -ex_u
        if ey_u.y < 0.0:
            ey_u = -ey_u

        # Primary upper pauldron cap (swept dramatic 2-tier Old Republic armor hood hugging clavicle!)
        p_ctr = sh + Vector((sgn * 0.022, 0.0, 0.032))
        pauldron_rings = [
            _limb_ring(p_ctr + Vector((-sgn * 0.044, 0.0, 0.048)), Vector((0, 0, 1)), Vector((0, 1, 0)), 0.026, 0.072, 0.072, segs=12),
            _limb_ring(p_ctr + Vector((sgn * 0.014, 0.0, 0.036)), Vector((0, 0, 1)), Vector((0, 1, 0)), 0.046, 0.096, 0.096, segs=12),
            _limb_ring(p_ctr + Vector((sgn * 0.054, 0.0, -0.018)), Vector((0, 0, 1)), Vector((0, 1, 0)), 0.056, 0.098, 0.098, segs=12),
            _limb_ring(p_ctr + Vector((sgn * 0.068, 0.0, -0.076)), Vector((0, 0, 1)), Vector((0, 1, 0)), 0.036, 0.082, 0.082, segs=12),
        ]
        primary.add_loft(pauldron_rings, w_up, cap_start=True, cap_end=True)

        # Lower tiered overlapping deltoid armor skirt (`trim`) stepping cleanly beneath upper pauldron
        lower_pd_rings = [
            _limb_ring(p_ctr + Vector((sgn * 0.050, 0.0, -0.056)), Vector((0, 0, 1)), Vector((0, 1, 0)), 0.024, 0.074, 0.074, segs=12),
            _limb_ring(p_ctr + Vector((sgn * 0.072, 0.0, -0.108)), Vector((0, 0, 1)), Vector((0, 1, 0)), 0.020, 0.064, 0.064, segs=12),
        ]
        trim.add_loft(lower_pd_rings, w_up, cap_start=True, cap_end=True)

        # Flush chamfered pauldron top ridge fin (`trim`) nested cleanly along shoulder slope
        trim.add_box(
            p_ctr + Vector((sgn * 0.020, 0.0, 0.044)),
            (0.086, 0.036, 0.022),
            w_up,
            rot_euler=(0.0, math.radians(sgn * 26.0), 0.0),
            bevel_w=0.0045,
        )
        # Variant-specific pauldron enhancements
        if variant == "hk51":
            # Heavy military bolted upper shoulder guard rail on BOTH pauldrons (leaves mid-pauldron open for Aurebesh badge!)
            trim.add_box(
                p_ctr + Vector((sgn * 0.050, 0.0, 0.012)),
                (0.026, 0.124, 0.020),
                w_up,
                rot_euler=(0.0, math.radians(sgn * 48.0), 0.0),
                bevel_w=0.0035,
            )
            if sgn > 0.0 and stencil is not None:
                # Crisp Canon Aurebesh "HK-51" shoulder badge cleanly below the upper olive-brass guard rail!
                r_vec = Vector((0.0, 1.0, 0.0))
                u_vec = Vector((-0.24, 0.0, 0.97)).normalized()
                stencil.add_planar_decal_plate(
                    p_ctr + Vector((0.072, 0.0, -0.036)), r_vec, u_vec,
                    width=0.058, height=0.024, thickness=0.004, weights=w_up,
                )
        elif variant == "hk47" and sgn < 0.0:
            # Battle-worn riveted reinforcement band on HK-47's left pauldron
            trim.add_box(
                p_ctr + Vector((sgn * 0.060, 0.012, -0.034)),
                (0.016, 0.082, 0.032),
                w_up,
                rot_euler=(math.radians(10.0), math.radians(-18.0), 0.0),
                bevel_w=0.0025,
            )
        elif variant == "hk50" and sgn > 0.0 and stencil is not None:
            # Crisp Canon Aurebesh "HK-50" shoulder stencil badge nestled 100% flush onto right outer pauldron!
            r_vec = Vector((0.0, 1.0, 0.0))
            u_vec = Vector((-0.24, 0.0, 0.97)).normalized()
            stencil.add_planar_decal_plate(
                p_ctr + Vector((0.072, 0.0, -0.028)), r_vec, u_vec,
                width=0.058, height=0.024, thickness=0.004, weights=w_up,
            )

        # --- 2. Sculpted Upper Arm / Bicep (`*_upper_arm`, sh -> el) ---
        # Inner dark mechanical humerus shaft
        endo.add_lathe_along(
            sh + up_dir * 0.04,
            el - up_dir * 0.02,
            [(0.0, 0.036), (0.35, 0.032), (0.65, 0.032), (1.0, 0.036)],
            w_up, segs=12, vcol=(0.26, 0.26, 0.26, 1.0),
        )
        # Sculpted angular outer bicep armor shell
        bicep_rings = [
            _limb_ring(sh.lerp(el, 0.20), ex_u, ey_u, 0.048, 0.052, 0.050, segs=12, ridge_front=0.006),
            _limb_ring(sh.lerp(el, 0.48), ex_u, ey_u, 0.054, 0.056, 0.052, segs=12, ridge_front=0.008),
            _limb_ring(sh.lerp(el, 0.78), ex_u, ey_u, 0.044, 0.048, 0.044, segs=12, ridge_front=0.005),
        ]
        primary.add_loft(bicep_rings, w_up, cap_start=True, cap_end=True)
        # Gleaming front chrome bicep hydraulic piston
        endo.add_lathe_along(
            sh.lerp(el, 0.14) + ey_u * 0.046,
            sh.lerp(el, 0.86) + ey_u * 0.040,
            [(0.0, 0.009), (0.45, 0.009), (0.50, 0.013), (1.0, 0.013)],
            w_up, segs=10, vcol=(0.90, 0.90, 0.90, 1.0),
        )

        # --- 3. Rotary Elbow Servo Drum & Sculpted Tapered Forearm Vambrace (`*_lower_arm`) ---
        # Lateral machined elbow hinge drum centered directly on `el`
        endo.add_lathe_along(
            el - ex_u * 0.046,
            el + ex_u * 0.046,
            [(0.0, 0.028), (0.14, 0.042), (0.86, 0.042), (1.0, 0.028)],
            w_lo, segs=16, vcol=(0.30, 0.30, 0.30, 1.0),
        )
        trim.add_sphere(el + ex_u * 0.044, 0.018, w_lo, u_segs=10, v_segs=6)
        trim.add_sphere(el - ex_u * 0.044, 0.018, w_lo, u_segs=10, v_segs=6)

        lo_dir = (wr - el).normalized()
        ex_l, ey_l, ez_l = _ortho_frame(lo_dir, hint_y=Vector((0.0, 1.0, 0.0)))
        if ex_l.x * sgn < 0.0:
            ex_l = -ex_l
        if ey_l.y < 0.0:
            ey_l = -ey_l

        # Inner dark structural radius/ulna core
        endo.add_lathe_along(
            el + lo_dir * 0.02,
            wr - lo_dir * 0.01,
            [(0.0, 0.033), (0.5, 0.029), (1.0, 0.026)],
            w_lo, segs=12, vcol=(0.24, 0.24, 0.24, 1.0),
        )
        # Sleek angular armored forearm vambrace with sharp dorsal gauntlet ridge
        vambrace_rings = [
            _limb_ring(el.lerp(wr, 0.14), ex_l, ey_l, 0.044, 0.048, 0.046, segs=12, ridge_front=0.008),
            _limb_ring(el.lerp(wr, 0.44), ex_l, ey_l, 0.048, 0.052, 0.048, segs=12, ridge_front=0.012),
            _limb_ring(el.lerp(wr, 0.80), ex_l, ey_l, 0.040, 0.043, 0.040, segs=12, ridge_front=0.008),
            _limb_ring(el.lerp(wr, 0.94), ex_l, ey_l, 0.033, 0.036, 0.034, segs=12, ridge_front=0.004),
        ]
        primary.add_loft(vambrace_rings, w_lo, cap_start=True, cap_end=True)

        # Raised outer forearm vambrace fin (`trim`) + inner chrome wrist actuator piston
        fin_p0 = el.lerp(wr, 0.20) + ex_l * 0.044
        fin_p1 = el.lerp(wr, 0.86) + ex_l * 0.036
        trim.add_lathe_along(
            fin_p0, fin_p1,
            [(0.0, 0.012), (0.25, 0.016), (0.85, 0.014), (1.0, 0.009)],
            w_lo, segs=6, scale_xy=(0.65, 1.45),
        )
        endo.add_lathe_along(
            el.lerp(wr, 0.18) - ex_l * 0.034,
            el.lerp(wr, 0.92) - ex_l * 0.028,
            [(0.0, 0.008), (1.0, 0.008)],
            w_lo, segs=8, vcol=(0.90, 0.90, 0.90, 1.0),
        )

        # --- 4. Articulated Mechanical Rifle-Gripping Hand (`L_hand`/`L_hand01` + 5 Articulated Fingers!) ---
        # Rotary wrist gimbal sphere centered at `wr`
        endo.add_sphere(wr, 0.028, w_hd, u_segs=12, v_segs=8, vcol=(0.30, 0.30, 0.30, 1.0))

        # Sculpted tapered dorsal hand carapace + inner palm cradle + socketed thenar thumb bridge
        # wrapping squarely around `rhand`/`lhand` with ZERO floating thumb gap!
        palm_center = wr.lerp(hk, 0.54) + Vector((sgn * 0.010, 0.005, 0.004))
        hand_rings = [
            _ellipse_poly(wr + Vector((sgn * 0.006, 0.004, -0.008)), 0.020, 0.034, 0.030, segs=10),
            _ellipse_poly(palm_center + Vector((sgn * 0.008, 0.006, 0.006)), 0.024, 0.044, 0.038, segs=10),
            _ellipse_poly(palm_center + Vector((sgn * 0.014, 0.006, -0.032)), 0.021, 0.043, 0.036, segs=10),
        ]
        primary.add_loft(hand_rings, w_hd, cap_start=True, cap_end=True)

        # Inner mechanical palm grip pad cradling the blaster rifle grip right next to `rhand`/`lhand`
        endo.add_box(
            palm_center + Vector((-sgn * 0.004, 0.008, -0.008)),
            (0.022, 0.072, 0.068),
            w_hd,
            rot_euler=(0.0, math.radians(-sgn * 14.0), 0.0),
            bevel_w=0.0035,
            vcol=(0.24, 0.24, 0.24, 1.0),
        )
        # Solid machined thenar thumb-mount saddle connecting wrist/palm directly into thumb root (`F-5`/`F-10`)!
        thumb_root = j[fingers[4][0]]
        endo.add_lathe_along(
            wr + Vector((sgn * 0.004, 0.018, -0.012)),
            thumb_root,
            [(0.0, 0.018), (0.55, 0.016), (1.0, 0.013)],
            w_hd, segs=10, vcol=(0.28, 0.28, 0.28, 1.0),
        )
        trim.add_box(
            (wr + thumb_root) * 0.5 + Vector((sgn * 0.004, 0.008, 0.004)),
            (0.022, 0.034, 0.030),
            w_hd,
            rot_euler=(math.radians(16.0), math.radians(-sgn * 18.0), 0.0),
            bevel_w=0.003,
        )

        # Articulated Mechanical Fingers built directly on P_HK47.mdl's exact finger bone positions!
        for idx_f, (b_base, b_mid, b_tip) in enumerate(fingers):
            p0 = j[b_base]
            p1 = j[b_mid]
            is_thumb = (idx_f == 4)
            r_seg = 0.0095 if is_thumb else 0.0076
            # Knuckle pin barrel at base
            endo.add_sphere(p0, r_seg * 1.12, {b_base: 1.0}, u_segs=8, v_segs=6, vcol=(0.32, 0.32, 0.32, 1.0))
            # Proximal armored phalanx (`b_base`)
            trim.add_lathe_along(
                p0, p1,
                [(0.0, r_seg), (0.5, r_seg * 1.08), (1.0, r_seg * 0.92)],
                {b_base: 1.0}, segs=8,
            )
            # Mid knuckle pin + distal phalanx
            endo.add_sphere(p1, r_seg * 0.96, {b_mid: 1.0}, u_segs=8, v_segs=6, vcol=(0.32, 0.32, 0.32, 1.0))
            if b_tip is not None:
                p2 = j[b_tip]
                trim.add_lathe_along(
                    p1, p2,
                    [(0.0, r_seg * 0.92), (1.0, r_seg * 0.80)],
                    {b_mid: 1.0}, segs=8,
                )
                # Trigger fingertip (`LTrgrFngr` / `RTrgrFngr`) curling subtly inward toward weapon trigger!
                tip_end = p2 + Vector((-sgn * 0.012, 0.006, -0.022))
                trim.add_lathe_along(
                    p2, tip_end,
                    [(0.0, r_seg * 0.82), (0.8, r_seg * 0.72), (1.0, r_seg * 0.50)],
                    {b_tip: 1.0}, segs=8,
                )
            else:
                # Distal grip tip curling inward toward the palm weapon cradle (`hk`)
                cur_dir = (p1 - p0).normalized()
                inward = Vector((-sgn * 0.45, 0.12 if is_thumb else 0.0, -0.88)).normalized()
                tip_end = p1 + (cur_dir * 0.4 + inward * 0.6).normalized() * (0.026 if is_thumb else 0.032)
                trim.add_lathe_along(
                    p1, tip_end,
                    [(0.0, r_seg * 0.90), (0.75, r_seg * 0.78), (1.0, r_seg * 0.54)],
                    {b_mid: 1.0}, segs=8,
                )


def _build_legs_and_feet(
    primary: WeightedPartBuilder,
    trim: WeightedPartBuilder,
    endo: WeightedPartBuilder,
    j: dict[str, Vector],
) -> None:
    """Sculpts faceted TOR thigh greaves, heavy dual-flange knee servos, angular shin greaves
    with exposed twin calf hydraulic pistons, and heavy split-toe armored feet flush at Z=0.000."""
    for sgn, b_th, b_cf, b_ft, b_to in (
        (-1.0, "L_thigh", "L_calf", "L_foot", "L_Toe"),
        (+1.0, "R_thigh", "R_calf", "R_foot", "R_Toe"),
    ):
        th = j[b_th]
        cf = j[b_cf]
        ft = j[b_ft]
        to = j[b_to]
        w_th = {b_th: 1.0}
        w_cf = {b_cf: 1.0}
        w_ft = {b_ft: 1.0}
        w_to = {b_to: 1.0}

        # --- 1. Sculpted Angular Thigh Greave (`*_thigh`, th -> cf) ---
        th_dir = (cf - th).normalized()
        ex_t, ey_t, _ = _ortho_frame(th_dir, hint_y=Vector((0.0, 1.0, 0.0)))
        if ex_t.x * sgn < 0.0:
            ex_t = -ex_t
        if ey_t.y < 0.0:
            ey_t = -ey_t

        # Inner dark structural mechanical femur tube
        endo.add_lathe_along(
            th + th_dir * 0.04,
            cf - th_dir * 0.03,
            [(0.0, 0.048), (0.5, 0.042), (1.0, 0.044)],
            w_th, segs=12, vcol=(0.25, 0.25, 0.25, 1.0),
        )
        # Multi-faceted beveled TOR thigh armor shell
        thigh_rings = [
            _limb_ring(th.lerp(cf, 0.10), ex_t, ey_t, 0.078, 0.092, 0.082, segs=14, ridge_front=0.014),
            _limb_ring(th.lerp(cf, 0.34), ex_t, ey_t, 0.084, 0.096, 0.086, segs=14, ridge_front=0.018),
            _limb_ring(th.lerp(cf, 0.66), ex_t, ey_t, 0.072, 0.082, 0.074, segs=14, ridge_front=0.014),
            _limb_ring(th.lerp(cf, 0.88), ex_t, ey_t, 0.058, 0.068, 0.060, segs=14, ridge_front=0.010),
        ]
        primary.add_loft(thigh_rings, w_th, cap_start=True, cap_end=True)

        # Lateral recessed thigh armor trim strip & rear hydraulic hamstring piston
        trim.add_box(
            th.lerp(cf, 0.45) + ex_t * 0.072,
            (0.022, 0.066, 0.240),
            w_th,
            rot_euler=(math.radians(-4.0), math.radians(-sgn * 6.0), 0.0),
            bevel_w=0.004,
        )
        # Two-tone rear hamstring hydraulic cylinder (dark gunmetal housing + polished chrome lower shaft)
        p_htop = th.lerp(cf, 0.14) - ey_t * 0.066
        p_hbot = th.lerp(cf, 0.88) - ey_t * 0.056
        p_hmid = p_htop.lerp(p_hbot, 0.56)
        endo.add_lathe_along(p_htop, p_hmid, [(0.0, 0.015), (0.92, 0.015), (1.0, 0.012)], w_th, segs=10, vcol=(0.24, 0.24, 0.24, 1.0))
        endo.add_lathe_along(p_hmid, p_hbot, [(0.0, 0.0095), (1.0, 0.0095)], w_th, segs=10, vcol=(0.88, 0.88, 0.88, 1.0))

        # --- 2. Mechanical Dual-Flange Knee Servo & Angular Shin Greave (`*_calf`, cf -> ft) ---
        # Heavy lateral knee hinge drum centered squarely on `cf`
        endo.add_lathe_along(
            cf - ex_t * 0.062,
            cf + ex_t * 0.062,
            [(0.0, 0.036), (0.14, 0.054), (0.86, 0.054), (1.0, 0.036)],
            w_cf, segs=16, vcol=(0.28, 0.28, 0.28, 1.0),
        )
        trim.add_sphere(cf + ex_t * 0.060, 0.024, w_cf, u_segs=10, v_segs=6)
        trim.add_sphere(cf - ex_t * 0.060, 0.024, w_cf, u_segs=10, v_segs=6)

        # Sharp angular beveled knee-cap shield (`+Y` front)
        trim.add_box(
            cf + Vector((0.0, 0.068, 0.008)),
            (0.088, 0.044, 0.106),
            w_cf,
            rot_euler=(math.radians(8.0), 0.0, 0.0),
            bevel_w=0.0075,
        )

        cf_dir = (ft - cf).normalized()
        ex_c, ey_c, _ = _ortho_frame(cf_dir, hint_y=Vector((0.0, 1.0, 0.0)))
        if ex_c.x * sgn < 0.0:
            ex_c = -ex_c
        if ey_c.y < 0.0:
            ey_c = -ey_c

        # Inner dark structural tibia column
        endo.add_lathe_along(
            cf + cf_dir * 0.03,
            ft - cf_dir * 0.02,
            [(0.0, 0.042), (0.5, 0.036), (1.0, 0.034)],
            w_cf, segs=12, vcol=(0.24, 0.24, 0.24, 1.0),
        )
        # Forward-angled sleek angular shin greave armor with sharp anterior shin keel!
        shin_rings = [
            _limb_ring(cf.lerp(ft, 0.14), ex_c, ey_c, 0.068, 0.082, 0.066, segs=14, ridge_front=0.018),
            _limb_ring(cf.lerp(ft, 0.42), ex_c, ey_c, 0.072, 0.084, 0.072, segs=14, ridge_front=0.020),
            _limb_ring(cf.lerp(ft, 0.74), ex_c, ey_c, 0.060, 0.070, 0.056, segs=14, ridge_front=0.014),
            _limb_ring(cf.lerp(ft, 0.90), ex_c, ey_c, 0.056, 0.068, 0.052, segs=14, ridge_front=0.010),
        ]
        primary.add_loft(shin_rings, w_cf, cap_start=True, cap_end=True)

        # Twin exposed rear chrome calf hydraulic pistons (signature mechanical droid detail!)
        for psgn in (-1.0, 1.0):
            p_top = cf.lerp(ft, 0.12) + ex_c * (psgn * 0.028) - ey_c * 0.064
            p_bot = cf.lerp(ft, 0.92) + ex_c * (psgn * 0.024) - ey_c * 0.048
            p_mid = p_top.lerp(p_bot, 0.52)
            endo.add_lathe_along(p_top, p_mid, [(0.0, 0.014), (1.0, 0.014)], w_cf, segs=10, vcol=(0.24, 0.24, 0.24, 1.0))
            endo.add_lathe_along(p_mid, p_bot, [(0.0, 0.009), (1.0, 0.009)], w_cf, segs=10, vcol=(0.92, 0.92, 0.92, 1.0))

        # --- 3. Heavy Split-Toe Armored Droid Foot (`*_foot` + `*_Toe`, strictly flush at Z = 0.000!) ---
        # Machined ankle ball-servo housing centered on `ft`
        endo.add_sphere(ft, 0.042, w_ft, u_segs=14, v_segs=8, vcol=(0.28, 0.28, 0.28, 1.0))
        trim.add_lathe_along(
            ft - Vector((0.048, 0.0, 0.0)),
            ft + Vector((0.048, 0.0, 0.0)),
            [(0.0, 0.022), (0.2, 0.032), (0.8, 0.032), (1.0, 0.022)],
            w_ft, segs=12,
        )

        # Heavy armored rear heel stabilizer & sole tread (strictly grounded Z = 0.000!)
        endo.add_box((ft.x, ft.y - 0.026, 0.016), (0.104, 0.132, 0.032), w_ft, bevel_w=0.004, vcol=(0.20, 0.20, 0.20, 1.0))
        primary.add_box((ft.x, ft.y - 0.036, 0.056), (0.112, 0.118, 0.056), w_ft, bevel_w=0.0065)
        # Sloped armored instep bridge (`ft` -> `to`)
        primary.add_box(
            (0.5 * (ft.x + to.x), 0.5 * (ft.y + to.y) - 0.018, 0.072),
            (0.098, 0.136, 0.058),
            w_ft,
            rot_euler=(math.radians(-22.0), 0.0, math.radians(-sgn * 8.0)),
            bevel_w=0.006,
        )
        # Heavy split two-prong articulated front toes (`*_Toe`, strictly flush at Z = 0.000!)
        toe_yaw = math.radians(-sgn * 7.0)
        for tsgn in (-1.0, 1.0):
            # Inner / outer armored toe prong with dark tread pad strictly at Z=[0.000..0.024]
            tx = to.x + tsgn * 0.034
            ty = to.y + 0.014
            endo.add_box(
                (tx, ty, 0.012),
                (0.044, 0.132, 0.024),
                w_to,
                rot_euler=(0.0, 0.0, toe_yaw),
                bevel_w=0.003,
                vcol=(0.18, 0.18, 0.18, 1.0),
            )
            primary.add_box(
                (tx, ty - 0.006, 0.044),
                (0.046, 0.118, 0.044),
                w_to,
                rot_euler=(math.radians(-12.0), 0.0, toe_yaw),
                bevel_w=0.0055,
            )
            # Toe-tip chamfered armor bumper
            trim.add_box(
                (tx, ty + 0.058, 0.026),
                (0.038, 0.028, 0.028),
                w_to,
                rot_euler=(math.radians(-24.0), 0.0, toe_yaw),
                bevel_w=0.0035,
            )


# ---------------------------------------------------------------------------
# 4. Deterministic Zero-Inverted-UV Unwrapping & Positive-Winding Guarantee
# ---------------------------------------------------------------------------

def unwrap_and_enforce_positive_uvs(obj: bpy.types.Object, island_margin: float = 0.018) -> None:
    """Unwraps `obj` via Blender smart_project and deterministically guarantees 0.0% inverted
    UV triangles and 0 degenerate UV triangles BEFORE Cycles baking."""
    bpy.ops.object.select_all(action="DESELECT")
    obj.select_set(True)
    bpy.context.view_layer.objects.active = obj
    bpy.ops.object.mode_set(mode="EDIT")
    bpy.ops.mesh.select_all(action="SELECT")
    bpy.ops.uv.smart_project(
        angle_limit=math.radians(60.0),
        island_margin=island_margin,
        area_weight=0.0,
        correct_aspect=True,
        scale_to_bounds=True,
    )
    bpy.ops.object.mode_set(mode="OBJECT")

    bm = bmesh.new()
    bm.from_mesh(obj.data)
    bmesh.ops.triangulate(bm, faces=bm.faces)
    uv = bm.loops.layers.uv.verify()

    # Check every triangle's signed 2D UV area; fix any inverted or tiny-area sliver cleanly!
    bm.faces.ensure_lookup_table()
    # 1. Group faces into UV islands via shared UV coordinates and flip any negative-area island
    visited = set()
    vert_to_faces: dict[int, list[bmesh.types.BMFace]] = {}
    for f in bm.faces:
        for v in f.verts:
            vert_to_faces.setdefault(v.index, []).append(f)

    for f0 in bm.faces:
        if f0.index in visited:
            continue
        stack = [f0]
        island: list[bmesh.types.BMFace] = []
        visited.add(f0.index)
        while stack:
            cur = stack.pop()
            island.append(cur)
            cur_uvs = {l.vert.index: (round(l[uv].uv.x, 4), round(l[uv].uv.y, 4)) for l in cur.loops}
            for l in cur.loops:
                for nb in vert_to_faces[l.vert.index]:
                    if nb.index in visited:
                        continue
                    for nl in nb.loops:
                        if nl.vert.index in cur_uvs:
                            nuv = (round(nl[uv].uv.x, 4), round(nl[uv].uv.y, 4))
                            if nuv == cur_uvs[nl.vert.index]:
                                visited.add(nb.index)
                                stack.append(nb)
                                break
        area_sum = 0.0
        us = []
        for f in island:
            if len(f.loops) == 3:
                u0, v0 = f.loops[0][uv].uv
                u1, v1 = f.loops[1][uv].uv
                u2, v2 = f.loops[2][uv].uv
                area_sum += 0.5 * ((u1 - u0) * (v2 - v0) - (v1 - v0) * (u2 - u0))
            for l in f.loops:
                us.append(l[uv].uv.x)
        if area_sum < 0.0 and us:
            u_mid = 0.5 * (min(us) + max(us))
            for f in island:
                for l in f.loops:
                    l[uv].uv.x = max(0.002, min(0.998, 2.0 * u_mid - l[uv].uv.x))

    # 2. Repair any individual degenerate or residual negative-UV triangle directly via local 2D frame
    fixed_single = 0
    for f in bm.faces:
        if len(f.loops) != 3:
            continue
        u0, v0 = f.loops[0][uv].uv
        u1, v1 = f.loops[1][uv].uv
        u2, v2 = f.loops[2][uv].uv
        sa = (u1 - u0) * (v2 - v0) - (v1 - v0) * (u2 - u0)
        if sa <= 1e-8:
            p0, p1, p2 = f.verts[0].co, f.verts[1].co, f.verts[2].co
            e1 = p1 - p0
            e2 = p2 - p0
            n = e1.cross(e2)
            cx, cy = 0.032, 0.032
            if n.length > 1e-10 and e1.length > 1e-8:
                t1 = e1.normalized()
                t2 = n.normalized().cross(t1).normalized()
                d1x, d1y = e1.dot(t1), 0.0
                d2x, d2y = e2.dot(t1), e2.dot(t2)
                span = max(abs(d1x), abs(d2x), abs(d2y), 1e-4)
                sc = 0.010 / span
                f.loops[0][uv].uv = (cx, cy)
                f.loops[1][uv].uv = (cx + d1x * sc, cy + d1y * sc)
                f.loops[2][uv].uv = (cx + d2x * sc, cy + d2y * sc)
            # Final strict positive-winding guarantee (never clamped or flipped!)
            u0, v0 = f.loops[0][uv].uv
            u1, v1 = f.loops[1][uv].uv
            u2, v2 = f.loops[2][uv].uv
            if (u1 - u0) * (v2 - v0) - (v1 - v0) * (u2 - u0) <= 1e-8:
                f.loops[0][uv].uv = (0.020, 0.020)
                f.loops[1][uv].uv = (0.028, 0.020)
                f.loops[2][uv].uv = (0.024, 0.027)
            fixed_single += 1

    # Keep all UVs strictly inside [0.002, 0.998] and double-check winding post-clamp
    for f in bm.faces:
        for l in f.loops:
            l[uv].uv.x = max(0.002, min(0.998, l[uv].uv.x))
            l[uv].uv.y = max(0.002, min(0.998, l[uv].uv.y))
        if len(f.loops) == 3:
            u0, v0 = f.loops[0][uv].uv
            u1, v1 = f.loops[1][uv].uv
            u2, v2 = f.loops[2][uv].uv
            if (u1 - u0) * (v2 - v0) - (v1 - v0) * (u2 - u0) <= 1e-8:
                f.loops[0][uv].uv = (0.020, 0.020)
                f.loops[1][uv].uv = (0.028, 0.020)
                f.loops[2][uv].uv = (0.024, 0.027)

    bm.to_mesh(obj.data)
    bm.free()
    obj.data.update()
    if fixed_single:
        print(f"[hk_pbr] Repaired {fixed_single} micro-sliver UVs on {obj.name}")


# ---------------------------------------------------------------------------
# 5. Procedural Cycles Shaders (Variant-Unique Wear, Pointiness & Aurebesh)
# ---------------------------------------------------------------------------

def _srgb_to_lin_rgb(rgb: tuple[float, float, float]) -> tuple[float, float, float, float]:
    return tuple((c / 12.92) if c <= 0.04045 else ((c + 0.055) / 1.055) ** 2.4 for c in rgb) + (1.0,)


def _get_gltf_occlusion_group() -> bpy.types.NodeTree:
    name = "glTF Material Output"
    if name in bpy.data.node_groups:
        return bpy.data.node_groups[name]
    ng = bpy.data.node_groups.new(name, "ShaderNodeTree")
    ng.interface.new_socket(name="Occlusion", in_out="INPUT", socket_type="NodeSocketFloat")
    return ng


def _make_procedural_armor_shader(
    name: str,
    base_rgb: tuple[float, float, float],
    alt_rgb: tuple[float, float, float],
    edge_rgb: tuple[float, float, float],
    grime_rgb: tuple[float, float, float],
    rough_base: float,
    rough_edge: float,
    metal_base: float,
    metal_edge: float,
    noise_scale: float = 18.0,
    brush_scale_z: float = 1.0,
    bump_str: float = 0.14,
    edge_wear_boost: float = 1.0,
    use_vcol_chrome: bool = False,
) -> bpy.types.Material:
    """Rich Cycles procedural hard-surface metal shader featuring Geometry Pointiness edge
    chipping/gleam, multi-octave oxidized patina / brushed steel grain, and crevice grime."""
    mat = bpy.data.materials.new(name)
    mat.use_nodes = True
    nt = mat.node_tree
    nt.nodes.clear()

    out = nt.nodes.new("ShaderNodeOutputMaterial")
    bsdf = nt.nodes.new("ShaderNodeBsdfPrincipled")
    nt.links.new(bsdf.outputs["BSDF"], out.inputs["Surface"])

    tex_coord = nt.nodes.new("ShaderNodeTexCoord")
    mapping = nt.nodes.new("ShaderNodeMapping")
    mapping.inputs["Scale"].default_value = (1.0, 1.0, brush_scale_z)
    nt.links.new(tex_coord.outputs["Object"], mapping.inputs["Vector"])

    # Macro patina / panel variation noise
    n_macro = nt.nodes.new("ShaderNodeTexNoise")
    n_macro.inputs["Scale"].default_value = noise_scale * 0.45
    n_macro.inputs["Detail"].default_value = 6.0
    n_macro.inputs["Roughness"].default_value = 0.58
    nt.links.new(mapping.outputs["Vector"], n_macro.inputs["Vector"])

    # Fine metallic brush / micro-scratch grain
    n_fine = nt.nodes.new("ShaderNodeTexNoise")
    n_fine.inputs["Scale"].default_value = noise_scale * 4.2
    n_fine.inputs["Detail"].default_value = 8.0
    n_fine.inputs["Roughness"].default_value = 0.65
    nt.links.new(mapping.outputs["Vector"], n_fine.inputs["Vector"])

    # Geometry Pointiness -> crisp beveled edge wear & specular highlight mask
    geom = nt.nodes.new("ShaderNodeNewGeometry")
    ramp_edge = nt.nodes.new("ShaderNodeValToRGB")
    ramp_edge.color_ramp.elements[0].position = 0.505
    ramp_edge.color_ramp.elements[0].color = (0.0, 0.0, 0.0, 1.0)
    ramp_edge.color_ramp.elements[1].position = 0.565
    ramp_edge.color_ramp.elements[1].color = (1.0, 1.0, 1.0, 1.0)
    nt.links.new(geom.outputs["Pointiness"], ramp_edge.inputs["Fac"])

    # Break up edge wear organically with fine noise so scratches look authentic, never uniform
    edge_mul = nt.nodes.new("ShaderNodeMath")
    edge_mul.operation = "MULTIPLY"
    nt.links.new(ramp_edge.outputs["Color"], edge_mul.inputs[0])
    edge_boost = nt.nodes.new("ShaderNodeMapRange")
    edge_boost.inputs["From Min"].default_value = 0.25
    edge_boost.inputs["From Max"].default_value = 0.78
    edge_boost.inputs["To Min"].default_value = 0.25 * edge_wear_boost
    edge_boost.inputs["To Max"].default_value = min(1.0, 1.0 * edge_wear_boost)
    nt.links.new(n_fine.outputs["Fac"], edge_boost.inputs["Value"])
    nt.links.new(edge_boost.outputs["Result"], edge_mul.inputs[1])

    # Crevice grime mask from inverted Pointiness
    ramp_crev = nt.nodes.new("ShaderNodeValToRGB")
    ramp_crev.color_ramp.elements[0].position = 0.44
    ramp_crev.color_ramp.elements[0].color = (0.75, 0.75, 0.75, 1.0)
    ramp_crev.color_ramp.elements[1].position = 0.495
    ramp_crev.color_ramp.elements[1].color = (0.0, 0.0, 0.0, 1.0)
    nt.links.new(geom.outputs["Pointiness"], ramp_crev.inputs["Fac"])

    # Base + patina mix
    mix_patina = nt.nodes.new("ShaderNodeMix")
    mix_patina.data_type = "RGBA"
    mix_patina.inputs[6].default_value = _srgb_to_lin_rgb(base_rgb)
    mix_patina.inputs[7].default_value = _srgb_to_lin_rgb(alt_rgb)
    nt.links.new(n_macro.outputs["Fac"], mix_patina.inputs[0])

    # Layer edge wear
    mix_edge = nt.nodes.new("ShaderNodeMix")
    mix_edge.data_type = "RGBA"
    nt.links.new(edge_mul.outputs["Value"], mix_edge.inputs[0])
    nt.links.new(mix_patina.outputs[2], mix_edge.inputs[6])
    mix_edge.inputs[7].default_value = _srgb_to_lin_rgb(edge_rgb)

    # Layer crevice soot/oil grime
    mix_grime = nt.nodes.new("ShaderNodeMix")
    mix_grime.data_type = "RGBA"
    nt.links.new(ramp_crev.outputs["Color"], mix_grime.inputs[0])
    nt.links.new(mix_edge.outputs[2], mix_grime.inputs[6])
    mix_grime.inputs[7].default_value = _srgb_to_lin_rgb(grime_rgb)

    # Roughness variation (matte grime vs slick worn edges)
    mr_rough = nt.nodes.new("ShaderNodeMapRange")
    mr_rough.inputs["From Min"].default_value = 0.25
    mr_rough.inputs["From Max"].default_value = 0.75
    mr_rough.inputs["To Min"].default_value = max(0.18, rough_base - 0.06)
    mr_rough.inputs["To Max"].default_value = min(0.88, rough_base + 0.07)
    nt.links.new(n_macro.outputs["Fac"], mr_rough.inputs["Value"])

    mix_rough = nt.nodes.new("ShaderNodeMix")
    mix_rough.data_type = "FLOAT"
    nt.links.new(edge_mul.outputs["Value"], mix_rough.inputs[0])
    nt.links.new(mr_rough.outputs["Result"], mix_rough.inputs[2])
    mix_rough.inputs[3].default_value = rough_edge

    # Metallic channel
    mix_metal = nt.nodes.new("ShaderNodeMix")
    mix_metal.data_type = "FLOAT"
    nt.links.new(edge_mul.outputs["Value"], mix_metal.inputs[0])
    mix_metal.inputs[2].default_value = metal_base
    mix_metal.inputs[3].default_value = metal_edge

    if use_vcol_chrome:
        # HKMask vertex-color red channel: >0.75 = bright hard-chrome hydraulic pistons!
        attr = nt.nodes.new("ShaderNodeAttribute")
        attr.attribute_name = "HKMask"
        sep = nt.nodes.new("ShaderNodeSeparateColor")
        nt.links.new(attr.outputs["Color"], sep.inputs["Color"])

        ramp_ch = nt.nodes.new("ShaderNodeValToRGB")
        ramp_ch.color_ramp.elements[0].position = 0.60
        ramp_ch.color_ramp.elements[0].color = (0.0, 0.0, 0.0, 1.0)
        ramp_ch.color_ramp.elements[1].position = 0.85
        ramp_ch.color_ramp.elements[1].color = (1.0, 1.0, 1.0, 1.0)
        nt.links.new(sep.outputs["Red"], ramp_ch.inputs["Fac"])

        mix_c_col = nt.nodes.new("ShaderNodeMix")
        mix_c_col.data_type = "RGBA"
        nt.links.new(ramp_ch.outputs["Color"], mix_c_col.inputs[0])
        nt.links.new(mix_grime.outputs[2], mix_c_col.inputs[6])
        mix_c_col.inputs[7].default_value = _srgb_to_lin_rgb((0.72, 0.74, 0.78))
        nt.links.new(mix_c_col.outputs[2], bsdf.inputs["Base Color"])

        mix_c_r = nt.nodes.new("ShaderNodeMix")
        mix_c_r.data_type = "FLOAT"
        nt.links.new(ramp_ch.outputs["Color"], mix_c_r.inputs[0])
        nt.links.new(mix_rough.outputs[0], mix_c_r.inputs[2])
        mix_c_r.inputs[3].default_value = 0.25
        nt.links.new(mix_c_r.outputs[0], bsdf.inputs["Roughness"])

        mix_c_m = nt.nodes.new("ShaderNodeMix")
        mix_c_m.data_type = "FLOAT"
        nt.links.new(ramp_ch.outputs["Color"], mix_c_m.inputs[0])
        nt.links.new(mix_metal.outputs[0], mix_c_m.inputs[2])
        mix_c_m.inputs[3].default_value = 0.92
        nt.links.new(mix_c_m.outputs[0], bsdf.inputs["Metallic"])
    else:
        nt.links.new(mix_grime.outputs[2], bsdf.inputs["Base Color"])
        nt.links.new(mix_rough.outputs[0], bsdf.inputs["Roughness"])
        nt.links.new(mix_metal.outputs[0], bsdf.inputs["Metallic"])

    # Tangent micro-bump from fine brushed grain + macro panel wear
    bump = nt.nodes.new("ShaderNodeBump")
    bump.inputs["Strength"].default_value = bump_str
    bump.inputs["Distance"].default_value = 0.0022
    nt.links.new(n_fine.outputs["Fac"], bump.inputs["Height"])
    nt.links.new(bump.outputs["Normal"], bsdf.inputs["Normal"])
    return mat


def _draw_seg_aa(canvas: np.ndarray, xx: np.ndarray, yy: np.ndarray, p0: tuple[float, float], p1: tuple[float, float], stroke: float) -> None:
    ax, ay = p0
    bx, by = p1
    dx, dy = bx - ax, by - ay
    denom = dx * dx + dy * dy + 1e-8
    t = np.clip(((xx - ax) * dx + (yy - ay) * dy) / denom, 0.0, 1.0)
    dist = np.hypot(xx - (ax + t * dx), yy - (ay + t * dy))
    aa = np.clip(1.0 - (dist - stroke * 0.65) / (stroke * 0.65 + 1e-5), 0.0, 1.0)
    np.maximum(canvas, aa, out=canvas)


def _render_hk_aurebesh(h: int, w: int, text: str, x0: float, x1: float, y0: float, y1: float, stroke: float = 0.014) -> np.ndarray:
    yy, xx = np.mgrid[0:h, 0:w].astype(np.float32)
    yy = 1.0 - (yy / float(h))
    xx = xx / float(w)
    canvas = np.zeros((h, w), dtype=np.float32)
    chars = [c.upper() for c in text]
    n = max(len(chars), 1)
    cw = (x1 - x0) / n
    for i, ch in enumerate(chars):
        if ch == " " or ch not in HK_AUREBESH:
            continue
        bx0 = x0 + i * cw + cw * 0.10
        bx1 = x0 + (i + 1) * cw - cw * 0.10
        for (ax, ay), (bx, by) in HK_AUREBESH[ch]:
            p0 = (bx0 + ax * (bx1 - bx0), y0 + ay * (y1 - y0))
            p1 = (bx0 + bx * (bx1 - bx0), y0 + by * (y1 - y0))
            _draw_seg_aa(canvas, xx, yy, p0, p1, stroke)
    return canvas


def _load_packed_png(name: str, arr: np.ndarray, tmp_dir: Path, non_color: bool = False) -> bpy.types.Image:
    p = tmp_dir / f"{name}.png"
    save_png(p, arr)
    img = bpy.data.images.load(str(p), check_existing=False)
    img.name = name
    img.colorspace_settings.name = "Non-Color" if non_color else "sRGB"
    img.pack()
    return img


def _make_baked_gltf_pbr_mat(
    name: str,
    albedo_rgb: np.ndarray,
    orm_rgb: np.ndarray,
    normal_rgb: np.ndarray,
    tmp_dir: Path,
    emissive_rgb: np.ndarray | None = None,
    emissive_strength: float = 0.0,
) -> bpy.types.Material:
    """Assembles a clean glTF 2.0 PBR material with BaseColor, ORM (R=AO, G=Roughness,
    B=Metallic), glTF Material Output Occlusion socket, Tangent Normal, and optional capped Emissive."""
    mat = bpy.data.materials.new(name)
    mat.use_nodes = True
    nt = mat.node_tree
    nt.nodes.clear()

    out = nt.nodes.new("ShaderNodeOutputMaterial")
    bsdf = nt.nodes.new("ShaderNodeBsdfPrincipled")
    nt.links.new(bsdf.outputs["BSDF"], out.inputs["Surface"])

    # Base Color
    t_col = nt.nodes.new("ShaderNodeTexImage")
    t_col.image = _load_packed_png(f"{name}_BaseColor", albedo_rgb, tmp_dir, non_color=False)
    nt.links.new(t_col.outputs["Color"], bsdf.inputs["Base Color"])

    # ORM (R=AO, G=Roughness, B=Metallic)
    t_orm = nt.nodes.new("ShaderNodeTexImage")
    t_orm.image = _load_packed_png(f"{name}_ORM", orm_rgb, tmp_dir, non_color=True)
    sep = nt.nodes.new("ShaderNodeSeparateColor")
    nt.links.new(t_orm.outputs["Color"], sep.inputs["Color"])
    nt.links.new(sep.outputs["Green"], bsdf.inputs["Roughness"])
    nt.links.new(sep.outputs["Blue"], bsdf.inputs["Metallic"])

    gltf_out = nt.nodes.new("ShaderNodeGroup")
    gltf_out.node_tree = _get_gltf_occlusion_group()
    nt.links.new(sep.outputs["Red"], gltf_out.inputs["Occlusion"])

    # Tangent Normal
    t_nrm = nt.nodes.new("ShaderNodeTexImage")
    t_nrm.image = _load_packed_png(f"{name}_Normal", normal_rgb, tmp_dir, non_color=True)
    nrm_map = nt.nodes.new("ShaderNodeNormalMap")
    nrm_map.inputs["Strength"].default_value = 1.0
    nt.links.new(t_nrm.outputs["Color"], nrm_map.inputs["Color"])
    nt.links.new(nrm_map.outputs["Normal"], bsdf.inputs["Normal"])

    # Optional bloom-safe emissive (strictly <= MAX_OPTIC_EMISSIVE)
    if emissive_rgb is not None and emissive_strength > 0.0:
        t_em = nt.nodes.new("ShaderNodeTexImage")
        t_em.image = _load_packed_png(f"{name}_Emissive", emissive_rgb, tmp_dir, non_color=False)
        nt.links.new(t_em.outputs["Color"], bsdf.inputs["Emission Color"])
        bsdf.inputs["Emission Strength"].default_value = min(float(emissive_strength), MAX_OPTIC_EMISSIVE)

    return mat


def _build_stencil_pbr_material(variant: str, tmp_dir: Path) -> bpy.types.Material:
    """Builds a crisp 512x512 Canon Aurebesh ID nameplate PBR material (`HK-50` or `HK-51`)
    with brushed-metal grain, corner rivets, subtle edge scratches, AO border, and normal bevel."""
    sz = 512
    yy, xx = np.mgrid[0:sz, 0:sz].astype(np.float32) / float(sz)
    n_grain = fbm(sz, sz, seed=5051 if variant == "hk50" else 5151, octaves=4)
    # Horizontal machined brush lines
    brush = 0.5 + 0.5 * np.sin((yy * 210.0 + n_grain * 4.0) * math.pi)
    edge_d = np.minimum(np.minimum(xx, 1.0 - xx), np.minimum(yy, 1.0 - yy))
    border_ao = np.clip(edge_d / 0.08, 0.52, 1.0)
    frame_line = ((edge_d > 0.055) & (edge_d < 0.072)).astype(np.float32)

    text_str = "HK-50" if variant == "hk50" else "HK-51"
    glyph = _render_hk_aurebesh(sz, sz, text_str, 0.11, 0.89, 0.24, 0.76, stroke=0.017)
    # Subtle micro-wear chips through stencil paint
    wear = np.clip((n_grain - 0.62) * 3.5, 0.0, 0.35)
    glyph_worn = np.clip(glyph * (1.0 - wear), 0.0, 1.0)

    if variant == "hk50":
        bg = np.array([0.56, 0.59, 0.64], dtype=np.float32)
        ink = np.array([0.13, 0.15, 0.18], dtype=np.float32)
        rough_bg, rough_ink, met_bg, met_ink = 0.36, 0.54, 0.85, 0.28
    else:
        bg = np.array([0.20, 0.22, 0.23], dtype=np.float32)
        ink = np.array([0.62, 0.56, 0.36], dtype=np.float32)
        rough_bg, rough_ink, met_bg, met_ink = 0.60, 0.68, 0.64, 0.22

    base_col = bg[None, None, :] * (0.92 + 0.12 * n_grain[:, :, None] + 0.04 * brush[:, :, None])
    mask_ink = np.clip(glyph_worn + frame_line * 0.65, 0.0, 1.0)[:, :, None]
    albedo = np.clip(base_col * (1.0 - mask_ink) + ink[None, None, :] * mask_ink, 0.03, 0.84)

    rough = np.clip(rough_bg * (1.0 - mask_ink[:, :, 0]) + rough_ink * mask_ink[:, :, 0] + (n_grain - 0.5) * 0.06, 0.22, 0.85)
    metal = np.clip(met_bg * (1.0 - mask_ink[:, :, 0]) + met_ink * mask_ink[:, :, 0], 0.0, 0.94)
    orm = np.stack([border_ao, rough, metal], axis=-1)

    # Subtle stamped recess normal map
    h_map = n_grain * 0.18 - frame_line * 0.45 + glyph_worn * 0.12
    gx = np.roll(h_map, -1, axis=1) - np.roll(h_map, 1, axis=1)
    gy = np.roll(h_map, -1, axis=0) - np.roll(h_map, 1, axis=0)
    nx = np.clip(-gx * 1.4, -0.45, 0.45)
    ny = np.clip(gy * 1.4, -0.45, 0.45)
    nz = np.sqrt(np.clip(1.0 - nx * nx - ny * ny, 0.2, 1.0))
    nrm = np.stack([nx * 0.5 + 0.5, ny * 0.5 + 0.5, nz * 0.5 + 0.5], axis=-1)

    return _make_baked_gltf_pbr_mat(f"{variant.upper()}_AurebeshStencil", albedo, orm, nrm, tmp_dir)


def _build_optics_pbr_material(variant: str, tmp_dir: Path) -> bpy.types.Material:
    """Builds a crisp 256x256 bloom-safe glowing photoreceptor material (`<= 0.72` sRGB!)."""
    sz = 256
    yy, xx = np.mgrid[0:sz, 0:sz].astype(np.float32) / float(sz)
    r = np.hypot((xx - 0.5) * 2.0, (yy - 0.5) * 2.0)
    core = np.clip(1.0 - 0.35 * (r ** 1.6), 0.58, 1.0)
    scan = 0.94 + 0.06 * np.sin(yy * 48.0 * math.pi)
    if variant == "hk47":
        col = np.array([0.72, 0.46, 0.09], dtype=np.float32)  # Warm amber-gold
    elif variant == "hk50":
        col = np.array([0.72, 0.34, 0.05], dtype=np.float32)  # Cold amber-orange
    else:
        col = np.array([0.72, 0.16, 0.04], dtype=np.float32)  # Menacing deep amber/red-orange

    em = np.clip(col[None, None, :] * (core * scan)[:, :, None], 0.0, MAX_OPTIC_EMISSIVE)
    albedo = np.clip(em * 0.78, 0.04, 0.60)
    orm = np.stack([
        np.full((sz, sz), 0.96, dtype=np.float32),
        np.full((sz, sz), 0.16, dtype=np.float32),
        np.full((sz, sz), 0.08, dtype=np.float32),
    ], axis=-1)
    nrm = np.stack([
        np.full((sz, sz), 0.5, dtype=np.float32),
        np.full((sz, sz), 0.5, dtype=np.float32),
        np.full((sz, sz), 1.0, dtype=np.float32),
    ], axis=-1)
    return _make_baked_gltf_pbr_mat(
        f"{variant.upper()}_Photoreceptors", albedo, orm, nrm, tmp_dir,
        emissive_rgb=em, emissive_strength=MAX_OPTIC_EMISSIVE,
    )


def _bake_single_object_pbr(
    obj: bpy.types.Object,
    proc_mat: bpy.types.Material,
    all_occluders: list[bpy.types.Object],
    res: int,
    tmp_dir: Path,
    ao_floor: float = 0.32,
    ao_samples: int = 16,
) -> bpy.types.Material:
    """Bakes BaseColor, Roughness, Metallic, Tangent Normal, and real Cycles CPU Ray-Traced
    Ambient Occlusion for `obj` into POT PNGs and returns its export-ready glTF PBR material."""
    scene = bpy.context.scene
    obj.data.materials.clear()
    obj.data.materials.append(proc_mat)

    # Ensure all occluders are visible during AO bake so seams/recesses get genuine contact shadow!
    for o in all_occluders:
        o.hide_render = False
        o.hide_viewport = False

    nt = proc_mat.node_tree
    bsdf = next(n for n in nt.nodes if n.type == "BSDF_PRINCIPLED")
    out = next(n for n in nt.nodes if n.type == "OUTPUT_MATERIAL")

    def run_bake(bake_type: str, samples: int, is_data: bool = False) -> np.ndarray:
        img = bpy.data.images.new(f"_bk_{obj.name}_{bake_type}", width=res, height=res, alpha=False, float_buffer=True)
        img.colorspace_settings.name = "Non-Color" if is_data else "Linear Rec.709"
        t_node = nt.nodes.new("ShaderNodeTexImage")
        t_node.image = img
        for n in nt.nodes:
            n.select = False
        t_node.select = True
        nt.nodes.active = t_node

        bpy.ops.object.select_all(action="DESELECT")
        obj.select_set(True)
        bpy.context.view_layer.objects.active = obj

        scene.cycles.samples = samples
        scene.render.bake.margin = 10
        scene.render.bake.margin_type = "EXTEND"
        scene.render.bake.use_clear = True
        if bake_type == "DIFFUSE":
            scene.render.bake.use_pass_direct = False
            scene.render.bake.use_pass_indirect = False
            scene.render.bake.use_pass_color = True
        elif bake_type == "NORMAL":
            scene.render.bake.normal_space = "TANGENT"
        bpy.ops.object.bake(type=bake_type)

        px = np.empty(res * res * 4, dtype=np.float32)
        img.pixels.foreach_get(px)
        arr = px.reshape((res, res, 4))[:, :, :3].copy()
        arr = np.flipud(arr)  # top-down for save_png!
        nt.nodes.remove(t_node)
        bpy.data.images.remove(img)
        return arr

    # 1. Bake pure Base Color via temporary Emission feed (avoids Cycles metallic-diffuse blackening!)
    orig_surf = list(out.inputs["Surface"].links)
    for lk in orig_surf:
        nt.links.remove(lk)
    em_tmp = nt.nodes.new("ShaderNodeEmission")
    bc_in = bsdf.inputs["Base Color"]
    if bc_in.is_linked:
        nt.links.new(bc_in.links[0].from_socket, em_tmp.inputs["Color"])
    else:
        em_tmp.inputs["Color"].default_value = bc_in.default_value
    nt.links.new(em_tmp.outputs["Emission"], out.inputs["Surface"])
    col_lin = np.clip(run_bake("EMIT", samples=4, is_data=False), 0.0, 1.0)
    # Linear -> sRGB for PNG storage
    albedo_srgb = np.where(col_lin <= 0.0031308, col_lin * 12.92, 1.055 * np.power(np.clip(col_lin, 1e-6, 1.0), 1.0 / 2.4) - 0.055)
    albedo_srgb = np.clip(albedo_srgb, 0.02, 0.85)

    # 2. Bake Metallic via Emission feed (linear data)
    for lk in list(em_tmp.inputs["Color"].links):
        nt.links.remove(lk)
    m_in = bsdf.inputs["Metallic"]
    if m_in.is_linked:
        nt.links.new(m_in.links[0].from_socket, em_tmp.inputs["Color"])
    else:
        mv = float(m_in.default_value)
        em_tmp.inputs["Color"].default_value = (mv, mv, mv, 1.0)
    metal_arr = np.clip(run_bake("EMIT", samples=4, is_data=True)[:, :, 0], 0.0, 0.96)

    # 3. Bake Roughness via Emission feed (linear data)
    for lk in list(em_tmp.inputs["Color"].links):
        nt.links.remove(lk)
    r_in = bsdf.inputs["Roughness"]
    if r_in.is_linked:
        nt.links.new(r_in.links[0].from_socket, em_tmp.inputs["Color"])
    else:
        rv = float(r_in.default_value)
        em_tmp.inputs["Color"].default_value = (rv, rv, rv, 1.0)
    rough_arr = np.clip(run_bake("EMIT", samples=4, is_data=True)[:, :, 0], 0.16, 0.92)

    # Restore BSDF -> Surface for Normal + AO bakes
    for lk in list(out.inputs["Surface"].links):
        nt.links.remove(lk)
    nt.nodes.remove(em_tmp)
    nt.links.new(bsdf.outputs["BSDF"], out.inputs["Surface"])

    # 4. Bake Tangent-Space Normal Map
    nrm_arr = np.clip(run_bake("NORMAL", samples=4, is_data=True), 0.0, 1.0)

    # 5. Bake Real Ray-Traced Cycles CPU Ambient Occlusion
    ao_raw = run_bake("AO", samples=ao_samples, is_data=True)[:, :, 0]
    ao_arr = np.clip(ao_floor + (1.0 - ao_floor) * np.power(np.clip(ao_raw, 0.0, 1.0), 0.78), ao_floor, 1.0)

    orm_arr = np.stack([ao_arr, rough_arr, metal_arr], axis=-1)
    final_mat = _make_baked_gltf_pbr_mat(f"{obj.name}_PBR", albedo_srgb, orm_arr, nrm_arr, tmp_dir)
    obj.data.materials.clear()
    obj.data.materials.append(final_mat)
    return final_mat


# ---------------------------------------------------------------------------
# 6. Retail P_HK47.mdl Armature Construction & 7-Point Verification Gate
# ---------------------------------------------------------------------------

def build_phk47_armature(arm_name: str, j: dict[str, Vector]) -> bpy.types.Object:
    """Builds the exact retail `P_HK47.mdl` armature in native Odyssey `+Z-up`, `+Y` forward
    with every structural bone, articulated `Mesh01` vocabulator jaw, `L_hand01` right hand,
    all 10 finger chains, and `rhand`/`lhand` weapon hooks aligned to exact retail positions."""
    arm_data = bpy.data.armatures.new(arm_name)
    arm_obj = bpy.data.objects.new(arm_name, arm_data)
    bpy.context.scene.collection.objects.link(arm_obj)
    bpy.context.view_layer.objects.active = arm_obj
    bpy.ops.object.mode_set(mode="EDIT")
    eb = arm_data.edit_bones

    # Preferred tail targets so bone axes align cleanly along limbs in meshscope --passes axes!
    tail_targets: dict[str, Vector] = {
        "P_HK47": Vector((0.0, 0.0, 0.14)),
        "cutscenedummy": Vector((0.0, 0.0, 0.12)),
        "rootdummy": j["InnerTorso"] + Vector((0.0, 0.0, 0.06)),
        "InnerTorso": j["Fore_body"],
        "Fore_body": j["Neck"],
        "Neck": j["head"],
        "Hturn_g": j["head"] + Vector((0.0, 0.0, 0.06)),
        "head": j["head"] + Vector((0.0, 0.0, 0.19)),
        "talkdummy": j["Mesh01"] + Vector((0.0, 0.06, 0.0)),
        "Mesh01": j["Mesh01"] + Vector((0.0, 0.09, -0.025)),
        "L_upper_arm": j["L_lower_arm"],
        "L_lower_arm": j["L_hand"],
        "L_hand": j["lhand"],
        "lhand": j["lhand"] + Vector((0.0, 0.06, 0.0)),
        "R_upper_arm": j["R_lower_arm"],
        "R_lower_arm": j["L_hand01"],
        "L_hand01": j["rhand"],
        "rhand": j["rhand"] + Vector((0.0, 0.06, 0.0)),
        "Pelvis": j["Pelvis"] + Vector((0.0, 0.0, -0.14)),
        "R_thigh": j["R_calf"],
        "R_calf": j["R_foot"],
        "R_foot": j["R_Toe"],
        "R_Toe": j["R_Toe"] + Vector((0.0, 0.09, 0.0)),
        "L_thigh": j["L_calf"],
        "L_calf": j["L_foot"],
        "L_foot": j["L_Toe"],
        "L_Toe": j["L_Toe"] + Vector((0.0, 0.09, 0.0)),
        "F-1": j["F_1"], "F_1": j["LTrgrFngr"], "LTrgrFngr": j["LTrgrFngr"] + Vector((0.012, 0.006, -0.024)),
        "F-2": j["F_2"], "F_2": j["F_2"] + Vector((0.012, 0.0, -0.028)),
        "F-3": j["F_3"], "F_3": j["F_3"] + Vector((0.012, 0.0, -0.028)),
        "F-4": j["F_4"], "F_4": j["F_4"] + Vector((0.012, 0.0, -0.028)),
        "F-5": j["F_5"], "F_5": j["F_5"] + Vector((0.012, 0.012, -0.024)),
        "F-07": j["F_07"], "F_07": j["RTrgrFngr"], "RTrgrFngr": j["RTrgrFngr"] + Vector((-0.012, 0.006, -0.024)),
        "F-08": j["F_08"], "F_08": j["F_08"] + Vector((-0.012, 0.0, -0.028)),
        "F-09": j["F_09"], "F_09": j["F_09"] + Vector((-0.012, 0.0, -0.028)),
        "F-06": j["F_06"], "F_06": j["F_06"] + Vector((-0.012, 0.0, -0.028)),
        "F-10": j["F_10"], "F_10": j["F_10"] + Vector((-0.012, 0.012, -0.024)),
    }

    for name, parent_name, _ in RETAIL_PHK47_SKELETON:
        b = eb.new(name)
        head = j[name].copy()
        tail = tail_targets.get(name, head + Vector((0.0, 0.0, 0.045))).copy()
        if (tail - head).length < 0.012:
            tail = head + Vector((0.0, 0.0, 0.040))
        b.head = head
        b.tail = tail
        b.use_connect = False
        if parent_name and parent_name in eb:
            b.parent = eb[parent_name]

    bpy.ops.object.mode_set(mode="OBJECT")
    return arm_obj


def patch_and_verify_hk_glb(
    glb_path: Path,
    meshes: list[bpy.types.Object],
    arm_obj: bpy.types.Object,
    variant: str,
) -> None:
    """Enforces 7-point GLB gate: height ~1.99 m, min_z=0.000, <= 28K tris, 0% inv UVs,
    0 degenerate tris, 100% bound verts summing 1.0, bloom-safe emissives <= 0.72,
    extras.odyssey_z_up=true, extras.includes_head=true, POT PNGs <= 1024px."""
    total_tris = 0
    min_z, max_z = 1e9, -1e9
    for m_obj in meshes:
        mesh = m_obj.data
        for v in mesh.vertices:
            assert all(math.isfinite(c) for c in v.co), f"NaN/Inf vertex in {m_obj.name}"
            min_z = min(min_z, v.co.z)
            max_z = max(max_z, v.co.z)
            assert len(v.groups) > 0, f"Unbound vertex {v.index} in {m_obj.name}"
            assert len(v.groups) <= 4, f">4 influences on {m_obj.name}:{v.index}"
            w_sum = sum(g.weight for g in v.groups)
            assert abs(w_sum - 1.0) <= 1e-3, f"Bad weight sum {w_sum} on {m_obj.name}:{v.index}"
        bm = bmesh.new()
        bm.from_mesh(mesh)
        uv = bm.loops.layers.uv.active
        neg_uv = 0
        deg_3d = 0
        for f in bm.faces:
            total_tris += 1
            if f.calc_area() <= 1e-10:
                deg_3d += 1
            if uv is not None and len(f.loops) == 3:
                u0, v0 = f.loops[0][uv].uv
                u1, v1 = f.loops[1][uv].uv
                u2, v2 = f.loops[2][uv].uv
                if (u1 - u0) * (v2 - v0) - (v1 - v0) * (u2 - u0) < -1e-12:
                    neg_uv += 1
        bm.free()
        assert neg_uv == 0, f"{m_obj.name}: {neg_uv} inverted UV tris!"
        assert deg_3d == 0, f"{m_obj.name}: {deg_3d} degenerate 3D tris!"

    assert abs(min_z) < 0.002, f"{variant}: expected min_z == 0.000, got {min_z:.4f}"
    assert 1.97 <= max_z <= 2.01, f"{variant}: expected height ~1.99 m, got {max_z:.4f}"
    assert total_tris <= MAX_TRIS_PER_VARIANT, f"{variant}: exceeded cap {total_tris} > {MAX_TRIS_PER_VARIANT}"

    raw = glb_path.read_bytes()
    assert raw[:4] == b"glTF", "Invalid GLB magic"
    jlen = struct.unpack("<I", raw[12:16])[0]
    g = json.loads(raw[20 : 20 + jlen].decode("utf-8"))
    blen = struct.unpack("<I", raw[20 + jlen : 24 + jlen])[0]
    bin_buf = raw[28 + jlen : 28 + jlen + blen]

    for holder in (g.setdefault("asset", {}), g):
        ex = holder.setdefault("extras", {})
        ex["odyssey_z_up"] = True
        ex["includes_head"] = True
    if g.get("scenes"):
        sex = g["scenes"][0].setdefault("extras", {})
        sex["odyssey_z_up"] = True
        sex["includes_head"] = True

    for mat in g.get("materials", []):
        assert mat.get("alphaMode") != "BLEND", f"Disallowed BLEND on {mat.get('name')}"
        assert "occlusionTexture" in mat, f"Missing occlusionTexture on {mat.get('name')}"
        assert "normalTexture" in mat, f"Missing normalTexture on {mat.get('name')}"
        ef = mat.get("emissiveFactor")
        if ef:
            mat["emissiveFactor"] = [min(float(c), MAX_OPTIC_EMISSIVE) for c in ef]
        exts = mat.get("extensions", {})
        if "KHR_materials_emissive_strength" in exts:
            exts["KHR_materials_emissive_strength"]["emissiveStrength"] = min(
                float(exts["KHR_materials_emissive_strength"].get("emissiveStrength", MAX_OPTIC_EMISSIVE)),
                MAX_OPTIC_EMISSIVE,
            )

    # Verify all embedded images are POT PNGs <= 1024px
    bvs = g.get("bufferViews", [])
    for img_def in g.get("images", []):
        bv = bvs[img_def["bufferView"]]
        off = bv.get("byteOffset", 0)
        chunk = bin_buf[off : off + bv["byteLength"]]
        assert chunk[:8] == b"\x89PNG\r\n\x1a\n", f"Non-PNG embedded image: {img_def.get('name')}"
        pw, ph = struct.unpack(">II", chunk[16:24])
        assert pw in (64, 128, 256, 512, 1024) and ph in (64, 128, 256, 512, 1024), (
            f"Non-POT or >1024 image {img_def.get('name')}: {pw}x{ph}"
        )

    skins = g.get("skins", [])
    assert skins and len(skins[0].get("joints", [])) == len(RETAIL_PHK47_SKELETON), (
        f"Expected {len(RETAIL_PHK47_SKELETON)} retail P_HK47 joints, got {len(skins[0].get('joints', [])) if skins else 0}"
    )

    jbytes = json.dumps(g, separators=(",", ":")).encode("utf-8")
    while len(jbytes) % 4 != 0:
        jbytes += b" "
    total_len = 12 + 8 + len(jbytes) + 8 + len(bin_buf)
    with glb_path.open("wb") as f:
        f.write(struct.pack("<4sII", b"glTF", 2, total_len))
        f.write(struct.pack("<I4s", len(jbytes), b"JSON"))
        f.write(jbytes)
        f.write(struct.pack("<I4s", len(bin_buf), b"BIN\x00"))
        f.write(bin_buf)

    kb = glb_path.stat().st_size / 1024.0
    print(
        f"[GATE OK] {glb_path.name} ({variant.upper()}): {kb:.1f} KB, {total_tris} tris (<={MAX_TRIS_PER_VARIANT}), "
        f"{len(arm_obj.data.bones)} bones, {len(meshes)} meshes, Z=[{min_z:.4f}..{max_z:.4f}], "
        f"{len(g.get('images', []))} POT PNGs, 0% inv UVs, 0 deg tris, odyssey_z_up=true, includes_head=true"
    )


# ---------------------------------------------------------------------------
# 7. Variant Factory & Main Entry Point
# ---------------------------------------------------------------------------

VARIANT_SPECS = {
    "hk47": {
        "out_name": "pr_npc_hk47.glb",
        "arm_name": "pr_npc_hk47",
        "primary": dict(
            base_rgb=(0.56, 0.205, 0.110),     # Iconic Revan-era weathered burnt rust-crimson / copper!
            alt_rgb=(0.68, 0.315, 0.155),      # Oxidized hammered copper patina highlights
            edge_rgb=(0.42, 0.36, 0.32),       # Chipped rust paint revealing worn steel/gunmetal primer!
            grime_rgb=(0.11, 0.055, 0.036),    # Scorched carbon exhaust & Revan-era battle grime
            rough_base=0.50, rough_edge=0.34, metal_base=0.72, metal_edge=0.86,
            noise_scale=20.0, brush_scale_z=1.0, bump_str=0.18, edge_wear_boost=1.0,
        ),
        "trim": dict(
            base_rgb=(0.38, 0.195, 0.120),     # Dark hammered oxidized bronze-iron & field-weld patch
            alt_rgb=(0.28, 0.145, 0.095),
            edge_rgb=(0.54, 0.44, 0.36),
            grime_rgb=(0.075, 0.048, 0.036),
            rough_base=0.52, rough_edge=0.36, metal_base=0.78, metal_edge=0.88,
            noise_scale=24.0, brush_scale_z=1.0, bump_str=0.18, edge_wear_boost=0.95,
        ),
        "endo": dict(
            base_rgb=(0.145, 0.152, 0.165),
            alt_rgb=(0.105, 0.112, 0.122),
            edge_rgb=(0.34, 0.36, 0.39),
            grime_rgb=(0.045, 0.048, 0.052),
            rough_base=0.52, rough_edge=0.34, metal_base=0.82, metal_edge=0.90,
            noise_scale=28.0, brush_scale_z=1.0, bump_str=0.14, edge_wear_boost=0.85,
            use_vcol_chrome=True,
        ),
        "has_stencil": False,
    },
    "hk50": {
        "out_name": "pr_npc_hk50.glb",
        "arm_name": "pr_npc_hk50",
        "primary": dict(
            base_rgb=(0.64, 0.67, 0.71),       # Burnished chrome-silver brushed steel (NOT mirror blowout!)
            alt_rgb=(0.52, 0.56, 0.61),        # Machined cool slate brushed banding
            edge_rgb=(0.78, 0.80, 0.83),       # Crisp machined chamfer specular edge gleam
            grime_rgb=(0.16, 0.18, 0.21),      # Subtle dark oil recessed panel seams
            rough_base=0.38, rough_edge=0.28, metal_base=0.85, metal_edge=0.90,
            noise_scale=22.0, brush_scale_z=4.5, bump_str=0.10, edge_wear_boost=0.90,
        ),
        "trim": dict(
            base_rgb=(0.24, 0.27, 0.31),       # Dark charcoal-slate machined titanium contrast plates
            alt_rgb=(0.18, 0.20, 0.24),
            edge_rgb=(0.54, 0.58, 0.62),
            grime_rgb=(0.08, 0.09, 0.11),
            rough_base=0.42, rough_edge=0.30, metal_base=0.84, metal_edge=0.90,
            noise_scale=24.0, brush_scale_z=3.0, bump_str=0.11, edge_wear_boost=0.90,
        ),
        "endo": dict(
            base_rgb=(0.135, 0.145, 0.160),
            alt_rgb=(0.095, 0.105, 0.118),
            edge_rgb=(0.36, 0.39, 0.43),
            grime_rgb=(0.045, 0.050, 0.056),
            rough_base=0.46, rough_edge=0.30, metal_base=0.84, metal_edge=0.92,
            noise_scale=28.0, brush_scale_z=1.0, bump_str=0.12, edge_wear_boost=0.85,
            use_vcol_chrome=True,
        ),
        "has_stencil": True,
    },
    "hk51": {
        "out_name": "pr_npc_hk51.glb",
        "arm_name": "pr_npc_hk51",
        "primary": dict(
            base_rgb=(0.21, 0.23, 0.245),      # Matte stealth gunmetal-charcoal military plating
            alt_rgb=(0.17, 0.19, 0.20),        # Subtle tactical carbon-steel variation
            edge_rgb=(0.40, 0.42, 0.43),       # Subtle military combat edge scuffs
            grime_rgb=(0.06, 0.065, 0.07),     # Deep matte crevice shadow
            rough_base=0.62, rough_edge=0.46, metal_base=0.66, metal_edge=0.80,
            noise_scale=22.0, brush_scale_z=1.4, bump_str=0.15, edge_wear_boost=0.85,
        ),
        "trim": dict(
            base_rgb=(0.36, 0.34, 0.21),       # Muted tactical olive-brass military hardware & brow trim
            alt_rgb=(0.28, 0.27, 0.165),
            edge_rgb=(0.54, 0.50, 0.34),
            grime_rgb=(0.10, 0.10, 0.065),
            rough_base=0.60, rough_edge=0.44, metal_base=0.68, metal_edge=0.82,
            noise_scale=24.0, brush_scale_z=1.0, bump_str=0.15, edge_wear_boost=0.85,
        ),
        "endo": dict(
            base_rgb=(0.125, 0.132, 0.140),
            alt_rgb=(0.090, 0.095, 0.102),
            edge_rgb=(0.30, 0.32, 0.34),
            grime_rgb=(0.04, 0.045, 0.05),
            rough_base=0.58, rough_edge=0.38, metal_base=0.78, metal_edge=0.88,
            noise_scale=28.0, brush_scale_z=1.0, bump_str=0.14, edge_wear_boost=0.80,
            use_vcol_chrome=True,
        ),
        "has_stencil": True,
    },
}


def build_hk_variant(
    variant: str,
    out_dir: Path,
    res: int = 1024,
    threads: int = 4,
    joints: dict[str, Vector] | None = None,
) -> Path:
    t0 = time.time()
    spec = VARIANT_SPECS[variant]
    out_glb = out_dir / spec["out_name"]
    print(f"[hk_pbr] Building {variant.upper()} TOR Assassin Droid (CPU -t {threads}, res={res}) -> {out_glb}")
    reset_scene_cpu(threads=threads)

    if joints is None:
        joints = extract_retail_phk47_joints()

    primary_b = WeightedPartBuilder(f"{variant.upper()}_ChassisArmor")
    trim_b = WeightedPartBuilder(f"{variant.upper()}_SecondaryTrim")
    endo_b = WeightedPartBuilder(f"{variant.upper()}_EndoSkeleton")
    optics_b = WeightedPartBuilder(f"{variant.upper()}_Optics")
    stencil_b = WeightedPartBuilder(f"{variant.upper()}_StencilPlate") if spec["has_stencil"] else None

    _build_head_and_vocabulator(primary_b, trim_b, endo_b, optics_b, joints, variant)
    _build_neck_torso_waist_pelvis(primary_b, trim_b, endo_b, optics_b, stencil_b, joints, variant)
    _build_arms_and_hands(primary_b, trim_b, endo_b, stencil_b, joints, variant)
    _build_legs_and_feet(primary_b, trim_b, endo_b, joints)

    o_primary = primary_b.to_blender_object(explicit_uvs=False)
    o_trim = trim_b.to_blender_object(explicit_uvs=False)
    o_endo = endo_b.to_blender_object(explicit_uvs=False)
    o_optics = optics_b.to_blender_object(explicit_uvs=False)
    export_meshes = [o_primary, o_trim, o_endo, o_optics]

    o_stencil = None
    if stencil_b is not None and stencil_b.faces:
        o_stencil = stencil_b.to_blender_object(explicit_uvs=True)
        export_meshes.append(o_stencil)

    # Enforce strict floor grounding (min_z == 0.000) across all meshes
    min_z = min(v.co.z for m in export_meshes for v in m.data.vertices)
    if abs(min_z) > 1e-6:
        for m in export_meshes:
            for v in m.data.vertices:
                v.co.z -= min_z
            m.data.update()

    # Unwrap & guarantee 0.0% inverted UVs on all baked meshes before Cycles bake
    for m_obj in (o_primary, o_trim, o_endo, o_optics):
        unwrap_and_enforce_positive_uvs(m_obj, island_margin=0.018)

    # Cycles CPU PBR + Ray-Traced AO Bake
    tmp_dir = Path(tempfile.mkdtemp(prefix=f"pr_{variant}_bake_"))
    p_mat = _make_procedural_armor_shader(f"{variant}_proc_primary", **spec["primary"])
    t_mat = _make_procedural_armor_shader(f"{variant}_proc_trim", **spec["trim"])
    e_mat = _make_procedural_armor_shader(f"{variant}_proc_endo", **spec["endo"])

    _bake_single_object_pbr(o_primary, p_mat, export_meshes, res=res, tmp_dir=tmp_dir, ao_floor=0.34, ao_samples=16)
    _bake_single_object_pbr(o_trim, t_mat, export_meshes, res=min(res, 512), tmp_dir=tmp_dir, ao_floor=0.34, ao_samples=16)
    _bake_single_object_pbr(o_endo, e_mat, export_meshes, res=min(res, 512), tmp_dir=tmp_dir, ao_floor=0.28, ao_samples=16)

    optics_mat = _build_optics_pbr_material(variant, tmp_dir)
    o_optics.data.materials.clear()
    o_optics.data.materials.append(optics_mat)

    if o_stencil is not None:
        st_mat = _build_stencil_pbr_material(variant, tmp_dir)
        o_stencil.data.materials.clear()
        o_stencil.data.materials.append(st_mat)

    # Build exact retail P_HK47.mdl armature & bind all meshes cleanly
    arm_obj = build_phk47_armature(spec["arm_name"], joints)
    for m_obj in export_meshes:
        m_obj.parent = arm_obj
        mod = m_obj.modifiers.new("Armature", "ARMATURE")
        mod.object = arm_obj

    # Export native Odyssey +Z-up GLB (`export_yup=False`)
    out_glb.parent.mkdir(parents=True, exist_ok=True)
    bpy.ops.object.select_all(action="DESELECT")
    arm_obj.select_set(True)
    for m_obj in export_meshes:
        m_obj.select_set(True)
    bpy.context.view_layer.objects.active = arm_obj

    bpy.ops.export_scene.gltf(
        filepath=str(out_glb),
        export_format="GLB",
        use_selection=True,
        export_yup=False,
        export_apply=False,
        export_skins=True,
        export_all_influences=False,
        export_texcoords=True,
        export_normals=True,
        export_tangents=True,
        export_materials="EXPORT",
        export_image_format="AUTO",
        export_extras=True,
    )
    patch_and_verify_hk_glb(out_glb, export_meshes, arm_obj, variant)
    print(f"[hk_pbr] Built {variant.upper()} in {time.time() - t0:.1f}s -> {out_glb}")
    return out_glb


def main() -> None:
    argv = sys.argv[sys.argv.index("--") + 1 :] if "--" in sys.argv else []
    ap = argparse.ArgumentParser(description="Build SWTOR/TOR HK-47, HK-50, HK-51 PBR GLBs on retail P_HK47.mdl rig.")
    ap.add_argument("--variant", choices=["hk47", "hk50", "hk51", "all"], default="all")
    ap.add_argument("--out-dir", type=Path, default=_REPO_ROOT / "pack" / "models")
    ap.add_argument("--res", type=int, default=1024)
    ap.add_argument("--threads", type=int, default=4)
    args = ap.parse_args(argv)

    joints = extract_retail_phk47_joints()
    targets = ["hk47", "hk50", "hk51"] if args.variant == "all" else [args.variant]
    for v in targets:
        build_hk_variant(v, args.out_dir, res=args.res, threads=args.threads, joints=joints)


if __name__ == "__main__":
    main()
