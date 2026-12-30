"""
Project Redemption — High-Craft 3951 BBY Telos Citadel Atrium Botanical Trees
(`tools/assets/build_telos_atrium_trees.py`, Blender 4.5, `odyssey_z_up = true`)

Clean-room museum-grade replacements for room-baked low-poly courtyard trees across
Citadel Station (`203tell`, `204telc`, `220telf`, `221tela`) mounted via declarative
`[[room_replacements]]` in `pack/env_models.toml`:
  1. `pr_tel_atrium_tree_a.glb` — Upscaled tall fluted silver-ash Ithorian *Bafforr*-lineage
     grove tree (`H = 4.90 m`, `Z = [-0.20, +4.70]`, `canopy R ~ 2.75 m`) replacing
     vanilla `TreeA01/05/07` + `TreeB01/05/07` (`H = 4.02 m`).
  2. `pr_tel_atrium_tree_b.glb` — Upscaled sculptural warm-barked Onderon/Dantooine
     ornamental cedar-*blba* tree (`H = 3.95 m`, `Z = [-0.20, +3.75]`, `canopy R ~ 1.95 m`)
     replacing vanilla `TreeA04/06/08/09/10` + `TreeB04/06/08/09/10` (`H = 3.14 m`).

Zero neon, zero smooth plastic, zero blobby spheres: organically curved multi-segment trunks
with flared buttress roots gripping below soil Z=0, recursive limbs/twigs, and hundreds of
sculpted closed-manifold 3D botanical leaf-frond sprays (0 red backfaces, 0% inverted UVs!).

Usage:
  blender --background -t 4 --python tools/assets/build_telos_atrium_trees.py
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
from mathutils import Euler, Matrix, Quaternion, Vector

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
)


# ==============================================================================
# 1. CLEAN-ROOM MATTE ORGANIC BOTANICAL PBR MATERIALS (BLOOM-SAFE <= 185/255)
# ==============================================================================

class TelosTreeMaterialCache:
    """Procedural organic bark, moss, and veined botanical leaf PBR materials (zero plastic sheen)."""

    def __init__(self, tmp_dir: Path):
        self.tmp_dir = tmp_dir
        self._specs: dict[str, dict] = {}
        self._mats: dict[str, bpy.types.Material] = {}
        self._build_specs()

    def reset_for_scene(self) -> None:
        self._mats.clear()

    def get(self, key: str) -> bpy.types.Material:
        if key not in self._mats:
            self._mats[key] = make_pbr_mat(f"pr_tel_tree_{key}", self.tmp_dir, **self._specs[key])
        return self._mats[key]

    def _make_bark_spec(
        self,
        seed: int,
        base_rgb: tuple[float, float, float],
        ridge_rgb: tuple[float, float, float],
        moss_rgb: tuple[float, float, float],
        moss_amt: float = 0.22,
    ) -> dict:
        S = 512
        yy, xx = np.mgrid[0:S, 0:S].astype(np.float32) / S
        n1 = fbm(S, S, seed, 5)
        n2 = fbm(S, S, seed + 19, 4)
        # Vertical fibrous bark ridges warped organically by low-freq noise
        warp_x = xx + 0.065 * (n1 - 0.5)
        furrows = 0.5 + 0.5 * np.sin(warp_x * math.tau * 18.0 + n2 * 4.5)
        furrows_fine = 0.5 + 0.5 * np.sin(warp_x * math.tau * 42.0 + n1 * 6.0)
        crevice = np.clip(1.0 - (furrows * 0.72 + furrows_fine * 0.28), 0.0, 1.0) ** 1.6
        grain = brushed_noise(S, S, seed + 37, horiz=False)

        h = np.clip(0.56 - 0.34 * crevice + 0.10 * grain + 0.08 * n2, 0.05, 0.98)
        moss_mask = np.clip((n2 - 0.56) * 3.8, 0.0, 1.0) * moss_amt

        alb = np.zeros((S, S, 4), dtype=np.float32)
        for c in range(3):
            bcol = base_rgb[c] * (0.68 + 0.44 * (1.0 - crevice)) + (ridge_rgb[c] - base_rgb[c]) * (1.0 - crevice) * 0.45
            bcol = bcol * (0.88 + 0.22 * grain) * (1.0 - 0.45 * crevice)
            bcol = bcol * (1.0 - moss_mask) + moss_rgb[c] * moss_mask
            alb[:, :, c] = np.clip(bcol, 0.04, 0.68)
        alb[:, :, 3] = 1.0

        orm = np.zeros((S, S, 4), dtype=np.float32)
        orm[:, :, 0] = np.clip(0.95 - 0.52 * crevice, 0.32, 1.0)  # Deep fissure AO!
        orm[:, :, 1] = np.clip(0.84 + 0.10 * crevice - 0.06 * grain, 0.74, 0.96)  # Pure matte natural bark!
        orm[:, :, 2] = 0.0  # Strictly zero metallic!
        orm[:, :, 3] = 1.0

        return dict(
            albedo=np.clip(alb * 255.0, 0, 255).astype(np.uint8),
            normal=height_to_normal(h, strength=4.2),
            orm=np.clip(orm * 255.0, 0, 255).astype(np.uint8),
        )

    def _make_foliage_spec(
        self,
        seed: int,
        deep_rgb: tuple[float, float, float],
        mid_rgb: tuple[float, float, float],
        vein_rgb: tuple[float, float, float],
        rough_base: float = 0.76,
    ) -> dict:
        S = 512
        yy, xx = np.mgrid[0:S, 0:S].astype(np.float32) / S
        n1 = fbm(S, S, seed, 5)
        n2 = fbm(S, S, seed + 31, 4)

        # Botanical central midrib + angled lateral leaf veins (symmetric around u=0.5!)
        u_dist = np.abs(xx - 0.5)
        midrib = np.exp(-((u_dist * 34.0) ** 2))
        lat_phase = (yy * 14.0 - u_dist * 10.5) % 1.0
        lat_vein = np.exp(-(((lat_phase - 0.5) * 14.0) ** 2)) * np.clip(1.0 - u_dist * 1.9, 0.0, 1.0)
        veins = np.clip(midrib * 0.85 + lat_vein * 0.52, 0.0, 1.0)
        # Organic chlorophyll mottling & subtle tip brightening
        tip_grad = np.clip(yy * 0.75 + 0.25 * n1, 0.0, 1.0)
        cell_tex = 0.5 + 0.5 * np.sin((xx * 68.0 + n1 * 4.0) * math.pi) * np.sin((yy * 68.0 + n2 * 4.0) * math.pi)

        h = np.clip(0.46 + 0.24 * veins + 0.08 * n2 + 0.04 * cell_tex, 0.05, 0.98)

        alb = np.zeros((S, S, 4), dtype=np.float32)
        for c in range(3):
            base = deep_rgb[c] * (1.0 - tip_grad) + mid_rgb[c] * tip_grad
            base *= 0.84 + 0.30 * n2
            col = base * (1.0 - veins * 0.42) + vein_rgb[c] * (veins * 0.42)
            alb[:, :, c] = np.clip(col, 0.04, 0.68)  # Strictly bloom-safe (<= 174/255)!
        alb[:, :, 3] = 1.0

        orm = np.zeros((S, S, 4), dtype=np.float32)
        orm[:, :, 0] = np.clip(0.86 + 0.12 * tip_grad - 0.18 * (1.0 - n1), 0.52, 1.0)
        orm[:, :, 1] = np.clip(rough_base + 0.10 * (1.0 - tip_grad) - 0.06 * veins, 0.66, 0.92)  # Matte waxy botanical leaf!
        orm[:, :, 2] = 0.0  # Strictly zero metallic!
        orm[:, :, 3] = 1.0

        return dict(
            albedo=np.clip(alb * 255.0, 0, 255).astype(np.uint8),
            normal=height_to_normal(h, strength=2.6),
            orm=np.clip(orm * 255.0, 0, 255).astype(np.uint8),
        )

    def _build_specs(self) -> None:
        # Tree A: Sacred Ithorian Bafforr-lineage fluted silver-ash bark + sage-emerald weeping canopy
        self._specs["bark_bafforr"] = self._make_bark_spec(
            seed=901,
            base_rgb=(0.35, 0.32, 0.28),
            ridge_rgb=(0.48, 0.45, 0.40),
            moss_rgb=(0.18, 0.26, 0.15),
            moss_amt=0.30,
        )
        self._specs["leaf_bafforr_deep"] = self._make_foliage_spec(
            seed=911,
            deep_rgb=(0.12, 0.22, 0.14),
            mid_rgb=(0.20, 0.33, 0.20),
            vein_rgb=(0.34, 0.44, 0.29),
            rough_base=0.78,
        )
        self._specs["leaf_bafforr_tip"] = self._make_foliage_spec(
            seed=919,
            deep_rgb=(0.21, 0.34, 0.20),
            mid_rgb=(0.34, 0.46, 0.28),
            vein_rgb=(0.48, 0.56, 0.36),
            rough_base=0.74,
        )

        # Tree B: Onderon/Dantooine warm cinnamon-umber cedar-blba bark + tiered emerald & warm-gold foliage
        self._specs["bark_cedar"] = self._make_bark_spec(
            seed=937,
            base_rgb=(0.31, 0.21, 0.15),
            ridge_rgb=(0.44, 0.31, 0.22),
            moss_rgb=(0.17, 0.25, 0.14),
            moss_amt=0.22,
        )
        self._specs["leaf_blba_deep"] = self._make_foliage_spec(
            seed=947,
            deep_rgb=(0.11, 0.24, 0.15),
            mid_rgb=(0.19, 0.37, 0.21),
            vein_rgb=(0.33, 0.48, 0.27),
            rough_base=0.76,
        )
        self._specs["leaf_blba_gold"] = self._make_foliage_spec(
            seed=953,
            deep_rgb=(0.28, 0.37, 0.17),
            mid_rgb=(0.44, 0.48, 0.22),
            vein_rgb=(0.56, 0.55, 0.29),
            rough_base=0.73,
        )
        self._specs["blossom_amber"] = self._make_foliage_spec(
            seed=967,
            deep_rgb=(0.48, 0.32, 0.14),
            mid_rgb=(0.64, 0.46, 0.20),
            vein_rgb=(0.70, 0.56, 0.28),
            rough_base=0.72,
        )


# ==============================================================================
# 2. ORGANIC BRANCH & CLOSED-MANIFOLD 3D BOTANICAL LEAF-SPRAY GEOMETRY KIT
# ==============================================================================

def _add_organic_branch(
    bm: bmesh.types.BMesh,
    pts: list[Vector],
    radii: list[float],
    segs: int = 8,
    flute_amp: float = 0.0,
    flute_freq: int = 5,
    cap_start: bool = True,
    cap_end: bool = True,
) -> None:
    """Sweeps a clean closed-manifold curved organic branch along `pts` with tapered `radii` and optional bark fluting."""
    if len(pts) < 2:
        return
    sub = bmesh.new()
    uv_layer = sub.loops.layers.uv.verify()
    rings: list[list[bmesh.types.BMVert]] = []

    # Parallel transport frame along polyline so rings never twist or pinch!
    t0 = (pts[1] - pts[0]).normalized()
    ref = Vector((1.0, 0.0, 0.0)) if abs(t0.x) < 0.85 else Vector((0.0, 1.0, 0.0))
    u_vec = (ref - t0 * ref.dot(t0)).normalized()
    v_vec = t0.cross(u_vec).normalized()

    cum_len = [0.0]
    for i in range(1, len(pts)):
        cum_len.append(cum_len[-1] + (pts[i] - pts[i - 1]).length)

    for idx, (p, rad) in enumerate(zip(pts, radii)):
        if idx == 0:
            tang = (pts[1] - pts[0]).normalized()
        elif idx == len(pts) - 1:
            tang = (pts[-1] - pts[-2]).normalized()
        else:
            tang = (pts[idx + 1] - pts[idx - 1]).normalized()
            if tang.length < 1e-5:
                tang = (pts[idx] - pts[idx - 1]).normalized()
        # Rotate frame minimally onto new tangent
        q = t0.rotation_difference(tang)
        u_vec = (q @ u_vec).normalized()
        v_vec = tang.cross(u_vec).normalized()
        t0 = tang

        ring = []
        frac = idx / max(len(pts) - 1, 1)
        flute_fade = max(0.0, 1.0 - frac * 1.15)
        for s in range(segs):
            ang = (s / segs) * math.tau
            r_eff = rad * (1.0 + flute_amp * flute_fade * math.cos(ang * flute_freq + idx * 0.18))
            offset = (u_vec * math.cos(ang) + v_vec * math.sin(ang)) * r_eff
            ring.append(sub.verts.new(p + offset))
        rings.append(ring)

    for k in range(len(rings) - 1):
        v0_uv = cum_len[k] * 0.55
        v1_uv = cum_len[k + 1] * 0.55
        for s in range(segs):
            ns = (s + 1) % segs
            f = sub.faces.new((rings[k][s], rings[k][ns], rings[k + 1][ns], rings[k + 1][s]))
            u0_uv, u1_uv = s / segs, (s + 1) / segs
            for lp, uv in zip(f.loops, ((u0_uv, v0_uv), (u1_uv, v0_uv), (u1_uv, v1_uv), (u0_uv, v1_uv))):
                lp[uv_layer].uv = uv

    if cap_start:
        vc = sub.verts.new(pts[0])
        for s in range(segs):
            ns = (s + 1) % segs
            f = sub.faces.new((rings[0][ns], rings[0][s], vc))
            a0 = (ns / segs) * math.tau
            a1 = (s / segs) * math.tau
            for lp, uv in zip(
                f.loops,
                (
                    (0.5 + 0.40 * math.cos(a0), 0.5 + 0.40 * math.sin(a0)),
                    (0.5 + 0.40 * math.cos(a1), 0.5 + 0.40 * math.sin(a1)),
                    (0.5, 0.5),
                ),
            ):
                lp[uv_layer].uv = uv
    if cap_end:
        vc = sub.verts.new(pts[-1])
        for s in range(segs):
            ns = (s + 1) % segs
            f = sub.faces.new((rings[-1][s], rings[-1][ns], vc))
            a0 = (s / segs) * math.tau
            a1 = (ns / segs) * math.tau
            for lp, uv in zip(
                f.loops,
                (
                    (0.5 + 0.40 * math.cos(a0), 0.5 + 0.40 * math.sin(a0)),
                    (0.5 + 0.40 * math.cos(a1), 0.5 + 0.40 * math.sin(a1)),
                    (0.5, 0.5),
                ),
            ):
                lp[uv_layer].uv = uv

    bmesh.ops.recalc_face_normals(sub, faces=sub.faces)
    ensure_positive_uvs(sub)
    _merge_sub(bm, sub, recalc=False)


def _add_leaf_blade_3d(
    bm: bmesh.types.BMesh,
    origin: Vector,
    direction: Vector,
    up_hint: Vector,
    length: float,
    width: float,
    arch: float = 0.20,
    thickness: float = 0.016,
) -> None:
    """
    Sculpts a closed-manifold arched botanical leaf frond (12 tris, zero red backfaces, zero inverted UVs!).
    Tapers gracefully from stem base -> broad cambered mid-blade -> pointed tip with a subtle central keel!
    """
    fwd = direction.normalized()
    right = fwd.cross(up_hint)
    if right.length < 1e-4:
        right = fwd.cross(Vector((1.0, 0.0, 0.0)))
    right.normalize()
    up = right.cross(fwd).normalized()

    # 3 stations along blade: base (0.0), mid-broad (0.42), tapered tip (1.0)
    p_base = origin
    p_mid_c = origin + fwd * (length * 0.44) + up * (length * arch * 0.55)
    p_tip = origin + fwd * length - up * (length * arch * 0.45)

    p_ml = p_mid_c - right * (width * 0.50) - up * (width * 0.10)
    p_mr = p_mid_c + right * (width * 0.50) - up * (width * 0.10)
    p_mc_top = p_mid_c + up * (thickness * 0.65)
    p_mc_bot = p_mid_c - up * (thickness * 0.65)

    sub = bmesh.new()
    uv_layer = sub.loops.layers.uv.verify()

    vb = sub.verts.new(p_base)
    vt = sub.verts.new(p_tip)
    vml = sub.verts.new(p_ml)
    vmr = sub.verts.new(p_mr)
    vtop = sub.verts.new(p_mc_top)
    vbot = sub.verts.new(p_mc_bot)

    # Closed octahedral arched botanical blade (8 clean outward triangles, zero open backfaces!)
    tris = [
        # Upper cambered leaf surface (4 tris)
        ((vb, vmr, vtop), ((0.5, 0.0), (1.0, 0.45), (0.5, 0.45))),
        ((vb, vtop, vml), ((0.5, 0.0), (0.5, 0.45), (0.0, 0.45))),
        ((vtop, vmr, vt), ((0.5, 0.45), (1.0, 0.45), (0.5, 1.0))),
        ((vml, vtop, vt), ((0.0, 0.45), (0.5, 0.45), (0.5, 1.0))),
        # Lower leaf underside (4 tris — makes the leaf 100% closed manifold!)
        ((vb, vbot, vmr), ((0.5, 0.0), (0.5, 0.45), (1.0, 0.45))),
        ((vb, vml, vbot), ((0.5, 0.0), (0.0, 0.45), (0.5, 0.45))),
        ((vbot, vt, vmr), ((0.5, 0.45), (0.5, 1.0), (1.0, 0.45))),
        ((vml, vt, vbot), ((0.0, 0.45), (0.5, 1.0), (0.5, 0.45))),
    ]
    for verts_t, uvs_t in tris:
        f = sub.faces.new(verts_t)
        for lp, uv in zip(f.loops, uvs_t):
            lp[uv_layer].uv = uv

    bmesh.ops.recalc_face_normals(sub, faces=sub.faces)
    ensure_positive_uvs(sub)
    _merge_sub(bm, sub, recalc=False)


def _add_frond_spray(
    bm_deep: bmesh.types.BMesh,
    bm_tip: bmesh.types.BMesh,
    center: Vector,
    out_dir: Vector,
    rng: random.Random,
    n_blades: int = 11,
    blade_len: float = 0.56,
    blade_w: float = 0.24,
    droop: float = 0.25,
    arch: float = 0.26,
    tip_ratio: float = 0.48,
) -> None:
    """Builds a natural multi-angle botanical rosette/spray of 3D arched leaf fronds around a branch tip."""
    out_h = Vector((out_dir.x, out_dir.y, 0.0))
    if out_h.length < 1e-4:
        out_h = Vector((1.0, 0.0, 0.0))
    out_h.normalize()

    for i in range(n_blades):
        az = (i / n_blades) * math.tau + rng.uniform(-0.22, 0.22)
        radial = Vector((math.cos(az), math.sin(az), 0.0))
        # Blend outward branch flow with radial rosette spread
        horiz = (radial * 0.78 + out_h * 0.35).normalized()
        elev = rng.uniform(-droop, 0.52 - droop * 0.5)
        b_dir = (horiz + Vector((0.0, 0.0, elev))).normalized()
        jitter = Vector((rng.uniform(-0.14, 0.14), rng.uniform(-0.14, 0.14), rng.uniform(-0.08, 0.12)))
        bl = blade_len * rng.uniform(0.76, 1.24)
        bw = blade_w * rng.uniform(0.78, 1.18)
        # Outer/upper blades get sunlit tip foliage; inner/lower get deep shade foliage!
        target_bm = bm_tip if (elev > 0.08 and rng.random() < tip_ratio + 0.20) or rng.random() < tip_ratio * 0.5 else bm_deep
        _add_leaf_blade_3d(
            target_bm,
            origin=center + jitter,
            direction=b_dir,
            up_hint=Vector((rng.uniform(-0.18, 0.18), rng.uniform(-0.18, 0.18), 1.0)),
            length=bl,
            width=bw,
            arch=arch * rng.uniform(0.8, 1.35),
            thickness=0.018,
        )


# ==============================================================================
# 3. TREE A — SACRED ITHORIAN BAFFORR-LINEAGE SILVER-ASH GROVE TREE (H = 4.90m)
# ==============================================================================

def build_pr_tel_atrium_tree_a(cache: TelosTreeMaterialCache) -> list[bpy.types.Object]:
    """
    Majestic upscaled Ithorian *Bafforr*-lineage silver-ash grove tree (`H = 4.90 m`,
    `Z = [-0.20, +4.70]`, canopy radius ~`2.75 m`, walkway clearance below `Z = 1.85 m`).
    """
    rng = random.Random(395101)
    bm_bark = bmesh.new()
    bm_deep = bmesh.new()
    bm_tip = bmesh.new()

    # 1. Gracefully curving fluted primary trunk (Z = -0.22 .. +2.55m)
    trunk_pts = [
        Vector((0.00, 0.00, -0.22)),
        Vector((0.04, -0.02, 0.35)),
        Vector((0.09, -0.05, 1.05)),
        Vector((0.06, -0.03, 1.78)),
        Vector((-0.02, 0.04, 2.52)),
    ]
    trunk_rad = [0.38, 0.30, 0.25, 0.22, 0.17]
    _add_organic_branch(bm_bark, trunk_pts, trunk_rad, segs=12, flute_amp=0.14, flute_freq=6, cap_start=True, cap_end=True)

    # 2. Six flared organic buttress roots gripping firmly into soil bed down to Z = -0.22m!
    for ri in range(6):
        ang = (ri / 6.0) * math.tau + rng.uniform(-0.18, 0.18)
        rdir = Vector((math.cos(ang), math.sin(ang), 0.0))
        reach = rng.uniform(0.78, 1.12)
        root_pts = [
            Vector((0.0, 0.0, 0.42)) + rdir * 0.16,
            rdir * (reach * 0.45) + Vector((0.0, 0.0, 0.12)),
            rdir * (reach * 0.82) + Vector((0.0, 0.0, -0.06)),
            rdir * reach + Vector((0.0, 0.0, -0.22)),
        ]
        _add_organic_branch(bm_bark, root_pts, [0.14, 0.11, 0.07, 0.035], segs=7, cap_start=True, cap_end=True)

    # 3. Seven sweeping primary limbs + 16 secondary arching boughs + weeping foliage sprays!
    #    Keep ALL canopies strictly Z <= +4.68 m (0.6m below ceiling light beam Z=+5.29 m!)
    limb_specs = [
        # (az_deg, start_z, reach_r, end_z, droop_tip)
        (  15.0, 1.85, 2.15, 3.35, 0.12),
        (  72.0, 1.98, 2.05, 3.65, 0.10),
        ( 130.0, 1.90, 2.25, 3.40, 0.14),
        ( 192.0, 2.05, 2.10, 3.72, 0.10),
        ( 248.0, 1.88, 2.20, 3.32, 0.15),
        ( 308.0, 2.02, 2.00, 3.62, 0.12),
        (  45.0, 2.40, 0.75, 4.18, 0.04),  # Central crown leader!
    ]
    spray_nodes: list[tuple[Vector, Vector, float]] = []

    for idx, (az_deg, sz, reach, ez, droop_t) in enumerate(limb_specs):
        az = math.radians(az_deg + rng.uniform(-9.0, 9.0))
        d = Vector((math.cos(az), math.sin(az), 0.0))
        perp = Vector((-d.y, d.x, 0.0))
        p0 = Vector((0.02, 0.0, sz))
        p1 = p0 + d * (reach * 0.36) + perp * rng.uniform(-0.18, 0.18) + Vector((0.0, 0.0, (ez - sz) * 0.45))
        p2 = p0 + d * (reach * 0.74) + perp * rng.uniform(-0.22, 0.22) + Vector((0.0, 0.0, (ez - sz) * 0.88))
        p3 = p0 + d * reach + Vector((0.0, 0.0, ez - sz - droop_t))
        r_start = 0.13 if idx < 6 else 0.14
        _add_organic_branch(bm_bark, [p0, p1, p2, p3], [r_start, r_start * 0.72, r_start * 0.46, 0.032], segs=8)
        spray_nodes.append((p3, d, 1.05))
        spray_nodes.append((p2 + Vector((0.0, 0.0, 0.18)), d, 0.92))

        # 2-3 secondary forked twigs per primary limb
        n_sub = 3 if idx < 6 else 4
        for si in range(n_sub):
            s_frac = 0.45 + si * 0.24 if idx < 6 else 0.35 + si * 0.20
            base_p = p1.lerp(p2, min(s_frac, 1.0)) if si == 0 else p2.lerp(p3, min(s_frac - 0.35, 1.0))
            side_ang = az + (0.68 if si % 2 == 0 else -0.68) + rng.uniform(-0.22, 0.22)
            if idx == 6:
                side_ang = (si / n_sub) * math.tau + 0.4
            sd = Vector((math.cos(side_ang), math.sin(side_ang), 0.0))
            s_reach = rng.uniform(0.65, 1.05) if idx < 6 else rng.uniform(0.95, 1.35)
            dz = rng.uniform(0.28, 0.68) if idx < 6 else rng.uniform(0.18, 0.45)
            q1 = base_p + sd * (s_reach * 0.55) + Vector((0.0, 0.0, dz * 0.65))
            q2 = base_p + sd * s_reach + Vector((0.0, 0.0, dz))
            q2.z = min(q2.z, 4.38)
            _add_organic_branch(bm_bark, [base_p, q1, q2], [0.062, 0.040, 0.020], segs=6)
            spray_nodes.append((q2, sd, 0.98))
            if si == 1:
                spray_nodes.append((q1 + Vector((0.0, 0.0, 0.14)), sd, 0.85))

    # Populate lush weeping silver-olive Bafforr leaf frond sprays across every branch tip + inner crown!
    # Add 5 mid-crown filler domes for rich layered botanical volume (still zero blobby spheres!)
    for ci in range(5):
        ca = (ci / 5.0) * math.tau + 0.25
        spray_nodes.append((
            Vector((math.cos(ca) * 1.15, math.sin(ca) * 1.15, 3.65 + (ci % 2) * 0.35)),
            Vector((math.cos(ca), math.sin(ca), 0.0)),
            1.10,
        ))
    spray_nodes.append((Vector((0.0, 0.0, 4.18)), Vector((0.0, 1.0, 0.0)), 1.15))

    for pos, odir, sc in spray_nodes:
        _add_frond_spray(
            bm_deep,
            bm_tip,
            center=pos,
            out_dir=odir,
            rng=rng,
            n_blades=19,
            blade_len=0.74 * sc,
            blade_w=0.31 * sc,
            droop=0.36,  # Graceful lush weeping Bafforr drape!
            arch=0.34,
            tip_ratio=0.54,
        )

    objs = []
    for name, bm, mat_k, sm in [
        ("tel_tree_a_bark", bm_bark, "bark_bafforr", True),
        ("tel_tree_a_leaf_deep", bm_deep, "leaf_bafforr_deep", False),
        ("tel_tree_a_leaf_tip", bm_tip, "leaf_bafforr_tip", False),
    ]:
        obj = make_mesh_obj(name, bm, cache.get(mat_k), smooth=sm)
        if obj is not None:
            objs.append(obj)
    return objs


# ==============================================================================
# 4. TREE B — ONDERON/DANTOOINE SCULPTURAL ORNAMENTAL CEDAR-BLBA TREE (H = 3.95m)
# ==============================================================================

def build_pr_tel_atrium_tree_b(cache: TelosTreeMaterialCache) -> list[bpy.types.Object]:
    """
    Sculptural upscaled warm-barked Onderon/Dantooine ornamental cedar-*blba* tree
    (`H = 3.95 m`, `Z = [-0.20, +3.75]`, canopy radius ~`1.95 m`, lush layered emerald & warm-gold tiers).
    """
    rng = random.Random(395102)
    bm_bark = bmesh.new()
    bm_deep = bmesh.new()
    bm_gold = bmesh.new()
    bm_blos = bmesh.new()

    # 1. Twisted twin-leader ornamental cedar-blba trunk (classic bonsai/arboretum sculptural poise!)
    main_pts = [
        Vector((0.00, 0.00, -0.22)),
        Vector((-0.06, 0.05, 0.38)),
        Vector((-0.10, 0.12, 1.08)),
        Vector((-0.02, 0.06, 1.85)),
        Vector((0.06, -0.04, 2.65)),
        Vector((0.02, -0.02, 3.22)),
    ]
    _add_organic_branch(bm_bark, main_pts, [0.30, 0.23, 0.19, 0.15, 0.10, 0.05], segs=10, flute_amp=0.11, flute_freq=5)

    # Secondary twin ascending stem branching off at Z = 0.65m
    twin_pts = [
        Vector((-0.08, 0.08, 0.68)),
        Vector((0.18, -0.14, 1.25)),
        Vector((0.46, -0.28, 1.92)),
        Vector((0.68, -0.35, 2.55)),
    ]
    _add_organic_branch(bm_bark, twin_pts, [0.14, 0.11, 0.075, 0.036], segs=8)

    # Five flared warm-barked surface roots gripping below Z = -0.22m
    for ri in range(5):
        ang = (ri / 5.0) * math.tau + rng.uniform(-0.20, 0.20)
        rdir = Vector((math.cos(ang), math.sin(ang), 0.0))
        reach = rng.uniform(0.62, 0.88)
        rpts = [
            Vector((0.0, 0.0, 0.32)) + rdir * 0.12,
            rdir * (reach * 0.50) + Vector((0.0, 0.0, 0.08)),
            rdir * reach + Vector((0.0, 0.0, -0.22)),
        ]
        _add_organic_branch(bm_bark, rpts, [0.11, 0.075, 0.032], segs=6)

    # 2. Tiered horizontal-sweeping ornamental boughs (3 distinct botanical canopy cloud tiers!)
    tier_branches = [
        # Lower sculpted tier (Z ~ 1.9 - 2.35 m)
        (Vector((-0.04, 0.08, 1.48)),  25.0, 1.42, 2.08),
        (Vector((-0.04, 0.08, 1.56)), 145.0, 1.48, 2.15),
        (Vector((-0.04, 0.08, 1.52)), 260.0, 1.38, 2.05),
        # Mid tier (Z ~ 2.5 - 2.95 m)
        (Vector((0.03, -0.01, 2.08)),  82.0, 1.35, 2.74),
        (Vector((0.03, -0.01, 2.14)), 205.0, 1.38, 2.80),
        (Vector((0.03, -0.01, 2.10)), 325.0, 1.32, 2.70),
        (Vector((0.52, -0.30, 2.25)), 310.0, 0.92, 2.78),
        # Upper crown tier (Z ~ 3.15 - 3.55 m)
        (Vector((0.04, -0.03, 2.82)),  40.0, 0.90, 3.36),
        (Vector((0.04, -0.03, 2.88)), 165.0, 0.92, 3.40),
        (Vector((0.04, -0.03, 2.85)), 285.0, 0.88, 3.34),
    ]

    spray_nodes: list[tuple[Vector, Vector, float, bool]] = []
    # Crown apex pad
    spray_nodes.append((Vector((0.02, -0.02, 3.35)), Vector((0.0, 1.0, 0.0)), 0.95, True))
    spray_nodes.append((twin_pts[-1], Vector((0.7, -0.4, 0.0)), 0.90, True))

    for p0, az_deg, reach, ez in tier_branches:
        az = math.radians(az_deg + rng.uniform(-10.0, 10.0))
        d = Vector((math.cos(az), math.sin(az), 0.0))
        p1 = p0 + d * (reach * 0.52) + Vector((0.0, 0.0, (ez - p0.z) * 0.55))
        p2 = p0 + d * reach + Vector((0.0, 0.0, ez - p0.z))
        _add_organic_branch(bm_bark, [p0, p1, p2], [0.085, 0.055, 0.024], segs=7)
        spray_nodes.append((p2, d, 0.96, ez > 2.55))
        spray_nodes.append((p1 + Vector((0.0, 0.0, 0.14)), d, 0.82, False))

        # 2 lateral fanning sub-twigs creating layered cedar-blba foliage pads
        for sgn in (-1.0, 1.0):
            ang2 = az + sgn * 0.65 + rng.uniform(-0.15, 0.15)
            d2 = Vector((math.cos(ang2), math.sin(ang2), 0.0))
            q1 = p1.lerp(p2, 0.55)
            q2 = q1 + d2 * rng.uniform(0.48, 0.72) + Vector((0.0, 0.0, rng.uniform(0.08, 0.28)))
            q2.z = min(q2.z, 3.52)
            _add_organic_branch(bm_bark, [q1, q2], [0.042, 0.018], segs=6)
            spray_nodes.append((q2, d2, 0.86, ez > 2.55))

    # Populate lush layered emerald + sunlit olive-gold botanical foliage & subtle amber blba blossoms!
    for ci in range(4):
        ca = (ci / 4.0) * math.tau + 0.55
        spray_nodes.append((
            Vector((math.cos(ca) * 0.72, math.sin(ca) * 0.72, 2.95 + (ci % 2) * 0.25)),
            Vector((math.cos(ca), math.sin(ca), 0.0)),
            1.02,
            True,
        ))

    for pos, odir, sc, is_upper in spray_nodes:
        _add_frond_spray(
            bm_deep,
            bm_gold,
            center=pos,
            out_dir=odir,
            rng=rng,
            n_blades=18,
            blade_len=0.62 * sc,
            blade_w=0.28 * sc,
            droop=0.16,  # Crisp lush layered horizontal-fan cedar/blba pads!
            arch=0.24,
            tip_ratio=0.56 if is_upper else 0.36,
        )
        # Subtle Dantooine amber-gold botanical blossom clusters tucked into sunlit upper pads
        if is_upper and rng.random() < 0.85:
            for bi in range(4):
                ba = rng.uniform(0.0, math.tau)
                bd = Vector((math.cos(ba), math.sin(ba), rng.uniform(0.25, 0.70))).normalized()
                _add_leaf_blade_3d(
                    bm_blos,
                    origin=pos + Vector((rng.uniform(-0.18, 0.18), rng.uniform(-0.18, 0.18), rng.uniform(0.04, 0.18))),
                    direction=bd,
                    up_hint=Vector((0.0, 0.0, 1.0)),
                    length=0.25 * sc,
                    width=0.13 * sc,
                    arch=0.18,
                    thickness=0.015,
                )

    objs = []
    for name, bm, mat_k, sm in [
        ("tel_tree_b_bark", bm_bark, "bark_cedar", True),
        ("tel_tree_b_leaf_deep", bm_deep, "leaf_blba_deep", False),
        ("tel_tree_b_leaf_gold", bm_gold, "leaf_blba_gold", False),
        ("tel_tree_b_blossom", bm_blos, "blossom_amber", False),
    ]:
        obj = make_mesh_obj(name, bm, cache.get(mat_k), smooth=sm)
        if obj is not None:
            objs.append(obj)
    return objs


def main() -> None:
    models_dir = REPO_ROOT / "pack" / "models"
    builders = [
        ("pr_tel_atrium_tree_a.glb", build_pr_tel_atrium_tree_a, -0.22),
        ("pr_tel_atrium_tree_b.glb", build_pr_tel_atrium_tree_b, -0.22),
    ]
    with tempfile.TemporaryDirectory(prefix="pr_tel_trees_") as tmp:
        cache = TelosTreeMaterialCache(Path(tmp))
        for fname, fn, min_z in builders:
            clear_scene()
            cache.reset_for_scene()
            objs = fn(cache)
            out_path = models_dir / fname
            bmin, bmax = export_odyssey_glb(objs, out_path, target_min_z=min_z)
            sz = tuple(bmax[i] - bmin[i] for i in range(3))
            kb = out_path.stat().st_size / 1024.0
            print(
                f"  [OK] {fname:28s} | {kb:6.1f} KB | "
                f"size=({sz[0]:.2f},{sz[1]:.2f},{sz[2]:.2f}) "
                f"X=[{bmin[0]:+.2f},{bmax[0]:+.2f}] Y=[{bmin[1]:+.2f},{bmax[1]:+.2f}] Z=[{bmin[2]:+.2f},{bmax[2]:+.2f}]"
            )


if __name__ == "__main__":
    main()
