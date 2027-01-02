#!/usr/bin/env python3
"""
Project Redemption — Telos Polar Plateau Disturbance ("The White Silence") Snowscape Arena
Clean-room Blender 4.5 + NumPy generator for `pack/models/pr_261_snowscape.glb`.

Design:
  - Local origin `(0, 0, 0)` aligned to `POLAR_VISION_CENTER = [400.0, 400.0, 120.0]`:
    1. `a_snow_floor`    (OPAQUE, ~2,256 tris): Pure-white powdery snow arena floor,
       100% flat at `Z = 0.000 m` for `r <= 20.5 m` (matching the `r = 20 m` walkable snow
       circle), transitioning C1-smoothly into serene wind-carved snowdrifts (`r = 20.5..63.2 m`)
       with subtle wind-ripple normal/sparkle PBR + calibrated snow-bounce emissive that dissolves
       imperceptibly into the `[0.78, 0.80, 0.83]` white horizon fog.
    2. `b_snow_skydome`  (BLEND alpha=1.0, single-sided inward, ~1,160 tris): Enclosing
       `radius = 62 m` ethereal all-white overcast polar dome (`Z = -3.5..+62.0 m`). Uses
       `alphaMode = BLEND` with `alpha = 1.0` so Pass 0 sun-shadow casting skips the dome
       (zero dark dome shadow over the arena!), while Pass 1 draws it solidly behind opaque
       floor/characters and strictly before the drifting snow veils (alphabetical `prim_idx`).
    3. `c_snow_veil_far` (BLEND, single-sided inward, `r = 36 m`, 256 tris) &
    4. `d_snow_veil_mid` (BLEND, single-sided inward, `r = 25 m`, 192 tris):
       Low-opacity diagonal wind-swept spindrift snow curtains with stationary `v=0`/`v=1`
       alpha feathering and purely horizontal `uv_scroll` (barber-pole drifting snow illusion,
       zero horizontal edge seams).

Usage:
  blender -b -t 4 --python tools/assets/build_env_261_snowscape.py -- --pack-dir pack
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

_ASSETS_DIR = str(Path(__file__).resolve().parent)
if _ASSETS_DIR not in sys.path:
    sys.path.insert(0, _ASSETS_DIR)

from build_env_pbr_lib import (  # noqa: E402
    clear_scene,
    ensure_positive_uvs,
    export_odyssey_glb,
    fbm,
    height_to_normal,
    make_pbr_mat,
)


def _smoothstep(edge0: float, edge1: float, x: float) -> float:
    t = max(0.0, min(1.0, (x - edge0) / max(edge1 - edge0, 1e-6)))
    return t * t * (3.0 - 2.0 * t)


def _snow_height(x: float, y: float) -> float:
    r = math.hypot(x, y)
    if r <= 20.5:
        return 0.0
    ang = math.atan2(y, x)
    s = _smoothstep(20.5, 48.0, r)
    s_outer = _smoothstep(20.5, 60.0, r)
    drift = (
        0.85 * math.sin(x * 0.072 + y * 0.044) * math.cos(y * 0.064 - x * 0.031)
        + 0.48 * math.sin(x * 0.135 - y * 0.105 + 1.1)
        + 0.28 * math.cos(r * 0.16 + ang * 3.0 - 0.7)
    )
    return max(0.0, s * (0.95 + 0.85 * s_outer + drift * (0.65 + 0.45 * s_outer)))


def _make_mesh_obj(
    name: str,
    bm: bmesh.types.BMesh,
    mat: bpy.types.Material,
    smooth: bool = True,
) -> bpy.types.Object:
    bmesh.ops.triangulate(bm, faces=bm.faces)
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


def _build_materials(tmp_dir: Path) -> dict[str, bpy.types.Material]:
    mats: dict[str, bpy.types.Material] = {}

    # 1. Pure-white powdery arctic snow floor (`512x512` seamless tileable)
    #    Calibrated with soft snow-bounce emissive (`0.54`) so under 261tel polar lighting
    #    it renders in `redeemed_pbr.wgsl` at sRGB ~[0.75..0.82, 0.78..0.84, 0.81..0.86],
    #    merging imperceptibly into the [0.78, 0.80, 0.83] white horizon fog.
    h = w = 512
    yy, xx = np.mgrid[0:h, 0:w].astype(np.float32)
    u = xx / w
    v = yy / h
    n_broad = fbm(h, w, 26101, octaves=4)
    n_fine = fbm(h, w, 26102, octaves=3)
    # Soft wind-carved sastrugi snow ripples (seamless periodic in U and V)
    warp = (n_broad - 0.5) * 0.45
    ripples = 0.5 + 0.5 * np.sin((u * 3.0 + v * 2.0 + warp) * math.tau)
    ripples2 = 0.5 + 0.5 * np.sin((u * 6.0 - v * 2.0 + warp * 1.4) * math.tau)
    height = np.clip(0.50 * n_broad + 0.30 * ripples + 0.12 * ripples2 + 0.08 * n_fine, 0.0, 1.0)

    # Pure powdery snow albedo with delicate pale-ice hollow tint for crisp depth & speed cues
    r_al = np.clip(0.915 + 0.070 * height, 0.0, 0.99)
    g_al = np.clip(0.935 + 0.055 * height, 0.0, 0.995)
    b_al = np.clip(0.960 + 0.036 * height, 0.0, 1.00)
    albedo = np.stack([r_al, g_al, b_al, np.ones((h, w), dtype=np.float32)], axis=-1)

    # Fine snow-crystal micro-glint specks in roughness (matte powder 0.78..0.90 + rare crystal 0.42)
    rng = np.random.default_rng(26103)
    sparkle_mask = (rng.random((h, w)) > 0.985).astype(np.float32)
    ao = np.clip(0.93 + 0.07 * height, 0.90, 1.00).astype(np.float32)
    rough = np.clip(0.89 - 0.11 * height - 0.38 * sparkle_mask, 0.42, 0.92).astype(np.float32)
    metal = np.zeros((h, w), dtype=np.float32)
    orm = np.stack([ao, rough, metal], axis=-1)
    normal = height_to_normal(height, strength=1.15)

    em_r = np.clip(0.84 + 0.055 * height, 0.0, 0.91)
    em_g = np.clip(0.865 + 0.050 * height, 0.0, 0.93)
    em_b = np.clip(0.895 + 0.045 * height, 0.0, 0.955)
    emissive_floor = np.stack([em_r, em_g, em_b], axis=-1).astype(np.float32)

    mats["floor"] = make_pbr_mat(
        "pr_261_snow_floor",
        tmp_dir,
        albedo,
        normal=normal,
        orm=orm,
        emissive=emissive_floor,
        emissive_strength=0.54,
        alpha_mode="OPAQUE",
        double_sided=False,
    )

    # 2. Enclosing All-White Sky-Dome (`512x256`, BLEND alpha=1.0, single-sided inward)
    #    `alphaMode=BLEND` skips Pass 0 sun-shadow casting completely while rendering solidly
    #    at alpha=1.0 behind opaque geometry and strictly before the drifting snow veils!
    sh, sw = 256, 512
    sy, sx = np.mgrid[0:sh, 0:sw].astype(np.float32)
    su = sx / sw
    sv = 1.0 - (sy / sh)  # sv=0 at skirt/horizon, sv=1 at zenith
    mist = fbm(sh, sw, 26109, octaves=3)
    # Fade subtle mist completely at both horizon (sv < 0.16) and zenith (sv > 0.80) for zero seams
    mist_band = np.clip((sv - 0.10) / 0.18, 0.0, 1.0) * np.clip((0.88 - sv) / 0.16, 0.0, 1.0)
    zen_t = np.clip(sv, 0.0, 1.0) ** 0.85
    # Bloom-safe ethereal white horizon matching [0.78, 0.80, 0.83] fog after shoulder roll-off
    sky_r = np.clip(0.845 - 0.026 * zen_t + (mist - 0.5) * 0.022 * mist_band, 0.78, 0.89)
    sky_g = np.clip(0.865 - 0.022 * zen_t + (mist - 0.5) * 0.020 * mist_band, 0.80, 0.91)
    sky_b = np.clip(0.892 - 0.016 * zen_t + (mist - 0.5) * 0.018 * mist_band, 0.83, 0.94)
    sky_emissive = np.stack([sky_r, sky_g, sky_b], axis=-1).astype(np.float32)
    # Matching ethereal snow-white matte albedo so sky-dome is seamless all-white both in
    # redemption.exe (fogged & unfogged) and in meshscope inspection!
    sky_albedo = np.stack([sky_r, sky_g, sky_b, np.ones((sh, sw), dtype=np.float32)], axis=-1).astype(np.float32)

    mats["skydome"] = make_pbr_mat(
        "pr_261_snow_skydome",
        tmp_dir,
        sky_albedo,
        emissive=sky_emissive,
        emissive_strength=0.72,
        roughness=0.98,
        metallic=0.0,
        alpha_mode="BLEND",
        double_sided=False,
    )

    # 3 & 4. Subtle Drifting Snow-Veil Sheets (horizontal uv_scroll + diagonal spindrift streaks +
    #        stationary v=0/v=1 alpha feathering -> zero horizontal cutoff seams!)
    def make_veil_mat(name: str, seed: int, max_alpha: float, scroll_u: float, freq_u: float, freq_v: float) -> bpy.types.Material:
        vh = vw = 512
        vy, vx = np.mgrid[0:vh, 0:vw].astype(np.float32)
        vu = vx / vw
        vv = 1.0 - (vy / vh)  # vv=0 bottom, vv=1 top
        t1 = fbm(vh, vw, seed, octaves=4)
        t2 = fbm(vh, vw, seed + 17, octaves=3)
        # Diagonal wind-swept snow streaks (seamless periodic in U)
        streak1 = (0.5 + 0.5 * np.sin((vu * freq_u + vv * freq_v + (t1 - 0.5) * 0.65) * math.tau)) ** 3
        streak2 = (0.5 + 0.5 * np.sin((vu * (freq_u * 2.0) + vv * (freq_v * 1.5) + (t2 - 0.5) * 0.8) * math.tau)) ** 5
        # Soft falling spindrift snowflakes (blurred dot scatter)
        flakes = np.clip((t2 - 0.62) / 0.28, 0.0, 1.0) ** 2.2
        # Smooth stationary fade to 0.0 at bottom (vv < 0.10) and top (vv > 0.72)
        v_fade = np.clip(vv / 0.12, 0.0, 1.0) * np.clip((1.0 - vv) / 0.30, 0.0, 1.0)
        v_fade = v_fade * v_fade * (3.0 - 2.0 * v_fade)

        density = np.clip(0.35 * t1 + 0.42 * streak1 + 0.35 * streak2 + 0.48 * flakes, 0.0, 1.0)
        alpha = np.clip(density * v_fade * max_alpha, 0.0, max_alpha)
        rgb_r = np.full((vh, vw), 0.89, dtype=np.float32)
        rgb_g = np.full((vh, vw), 0.91, dtype=np.float32)
        rgb_b = np.full((vh, vw), 0.94, dtype=np.float32)
        alb = np.stack([rgb_r, rgb_g, rgb_b, alpha], axis=-1).astype(np.float32)
        em = np.stack([rgb_r * 0.92, rgb_g * 0.93, rgb_b * 0.95], axis=-1).astype(np.float32)
        return make_pbr_mat(
            name,
            tmp_dir,
            alb,
            emissive=em,
            emissive_strength=0.72,
            roughness=0.88,
            metallic=0.0,
            alpha_mode="BLEND",
            double_sided=False,
            extras={"uv_scroll": [scroll_u, 0.0], "emissive_boost": 1.0},
        )

    mats["veil_far"] = make_veil_mat("pr_261_snow_veil_far", 26121, max_alpha=0.18, scroll_u=0.026, freq_u=4.0, freq_v=3.0)
    mats["veil_mid"] = make_veil_mat("pr_261_snow_veil_mid", 26137, max_alpha=0.13, scroll_u=-0.018, freq_u=6.0, freq_v=4.0)
    return mats


def _build_snow_floor(mat: bpy.types.Material) -> bpy.types.Object:
    bm = bmesh.new()
    uv_layer = bm.loops.layers.uv.verify()
    uv_scale = 8.5
    n_ang = 48
    radii = (
        2.2, 5.2, 8.8, 12.6, 16.5, 19.0, 20.5,
        22.2, 24.2, 26.4, 28.8, 31.4, 34.2, 37.2, 40.4,
        43.8, 47.4, 51.0, 54.8, 58.6, 61.2, 63.2,
    )

    center = bm.verts.new((0.0, 0.0, 0.0))
    rings: list[list[bmesh.types.BMVert]] = []
    for r in radii:
        ring = []
        for si in range(n_ang):
            ang = (si / n_ang) * math.tau
            x = math.cos(ang) * r
            y = math.sin(ang) * r
            z = _snow_height(x, y)
            ring.append(bm.verts.new((x, y, z)))
        rings.append(ring)

    # Center fan (strictly +Z upward CCW, planar UVs -> zero pinch, zero inverted UVs)
    r0 = rings[0]
    for si in range(n_ang):
        sn = (si + 1) % n_ang
        face = bm.faces.new((center, r0[si], r0[sn]))
        for lp in face.loops:
            co = lp.vert.co
            lp[uv_layer].uv = (co.x / uv_scale, co.y / uv_scale)

    # Concentric annular rings (strictly +Z upward CCW, planar UVs)
    for ri in range(len(rings) - 1):
        ra = rings[ri]
        rb = rings[ri + 1]
        for si in range(n_ang):
            sn = (si + 1) % n_ang
            face = bm.faces.new((ra[si], rb[si], rb[sn], ra[sn]))
            for lp in face.loops:
                co = lp.vert.co
                lp[uv_layer].uv = (co.x / uv_scale, co.y / uv_scale)

    return _make_mesh_obj("a_snow_floor", bm, mat, smooth=True)


def _build_skydome(mat: bpy.types.Material, radius: float = 62.0) -> bpy.types.Object:
    """Single-sided INWARD-facing enclosing polar sky-dome (`Z = -3.5..+62.0 m`) with
    strictly positive UV winding and non-degenerate zenith cap."""
    bm = bmesh.new()
    uv_layer = bm.loops.layers.uv.verify()
    n_ang = 40
    # Skirt below horizon (`-3.5 m`) up to `83 deg` elevation (14 quad bands + 40-tri zenith cap)
    elev_rings: list[tuple[float, float, float]] = [
        (radius, -3.5, 0.00),
    ]
    el_degs = (0.0, 5.0, 11.0, 18.0, 26.0, 35.0, 44.0, 53.0, 62.0, 70.0, 77.0, 83.0)
    for deg in el_degs:
        rad = math.radians(deg)
        v_coord = 0.06 + (deg / 90.0) * 0.88
        elev_rings.append((radius * math.cos(rad), radius * math.sin(rad), v_coord))

    grid: list[list[bmesh.types.BMVert]] = []
    for rr, zz, _ in elev_rings:
        ring = []
        for si in range(n_ang + 1):
            # Walk CW around +Z so (si -> si+1) is RIGHT from inside -> continuous U & inward normal!
            ang = -(si / n_ang) * math.tau
            ring.append(bm.verts.new((math.cos(ang) * rr, math.sin(ang) * rr, zz)))
        grid.append(ring)

    u_tiles = 2.0
    for ri in range(len(elev_rings) - 1):
        v0 = elev_rings[ri][2]
        v1 = elev_rings[ri + 1][2]
        for si in range(n_ang):
            u0 = (si / n_ang) * u_tiles
            u1 = ((si + 1) / n_ang) * u_tiles
            face = bm.faces.new((grid[ri][si], grid[ri][si + 1], grid[ri + 1][si + 1], grid[ri + 1][si]))
            for lp, uv in zip(face.loops, ((u0, v0), (u1, v0), (u1, v1), (u0, v1))):
                lp[uv_layer].uv = uv

    # Non-degenerate inward-facing zenith cap (points strictly downward/inward -Z)
    apex = bm.verts.new((0.0, 0.0, radius))
    top_ring = grid[-1]
    v_top = elev_rings[-1][2]
    for si in range(n_ang):
        u0 = (si / n_ang) * u_tiles
        u1 = ((si + 1) / n_ang) * u_tiles
        face = bm.faces.new((top_ring[si], top_ring[si + 1], apex))
        for lp, uv in zip(face.loops, ((u0, v_top), (u1, v_top), (0.5 * (u0 + u1), 1.0))):
            lp[uv_layer].uv = uv

    return _make_mesh_obj("b_snow_skydome", bm, mat, smooth=True)


def _build_inward_veil_cylinder(
    name: str,
    mat: bpy.types.Material,
    radius: float,
    z_bot: float,
    z_top: float,
    n_segs: int,
    v_rings: int,
    u_tiles: float,
) -> bpy.types.Object:
    """Single-sided INWARD-facing open drift cylinder with continuous positive UVs."""
    bm = bmesh.new()
    uv_layer = bm.loops.layers.uv.verify()
    grid: list[list[bmesh.types.BMVert]] = []
    for ri in range(v_rings + 1):
        tv = ri / v_rings
        z = z_bot + (z_top - z_bot) * tv
        # Slight organic inward lean at the top so the veil feels volumetric, not rigid
        r = radius * (1.0 - 0.06 * tv)
        ring = []
        for si in range(n_segs + 1):
            # Walk CW around +Z so (si -> si+1) is RIGHT from inside -> continuous U & inward normal!
            ang = -(si / n_segs) * math.tau
            ring.append(bm.verts.new((math.cos(ang) * r, math.sin(ang) * r, z)))
        grid.append(ring)

    for ri in range(v_rings):
        v0 = ri / v_rings
        v1 = (ri + 1) / v_rings
        for si in range(n_segs):
            u0 = (si / n_segs) * u_tiles
            u1 = ((si + 1) / n_segs) * u_tiles
            face = bm.faces.new((grid[ri][si], grid[ri][si + 1], grid[ri + 1][si + 1], grid[ri + 1][si]))
            for lp, uv in zip(face.loops, ((u0, v0), (u1, v0), (u1, v1), (u0, v1))):
                lp[uv_layer].uv = uv

    return _make_mesh_obj(name, bm, mat, smooth=True)


def main() -> None:
    argv = sys.argv[sys.argv.index("--") + 1 :] if "--" in sys.argv else []
    ap = argparse.ArgumentParser(description="Build Project Redemption 261tel Polar Vision Snowscape GLB.")
    ap.add_argument("--pack-dir", type=Path, default=Path("pack"))
    args = ap.parse_args(argv)

    out_glb = args.pack_dir / "models" / "pr_261_snowscape.glb"
    clear_scene()

    with tempfile.TemporaryDirectory(prefix="pr_261_snow_") as td:
        mats = _build_materials(Path(td))
        objs = [
            _build_snow_floor(mats["floor"]),
            _build_skydome(mats["skydome"], radius=62.0),
            _build_inward_veil_cylinder("c_snow_veil_far", mats["veil_far"], radius=36.0, z_bot=-0.5, z_top=22.0, n_segs=32, v_rings=4, u_tiles=3.0),
            _build_inward_veil_cylinder("d_snow_veil_mid", mats["veil_mid"], radius=25.0, z_bot=-0.5, z_top=16.0, n_segs=24, v_rings=4, u_tiles=2.0),
        ]
        # CRITICAL: target_min_z=None keeps the flat combat floor locked at EXACT Z=0.000 m!
        bmin, bmax = export_odyssey_glb(objs, out_glb, target_min_z=None)
        sx, sy, sz = bmax[0] - bmin[0], bmax[1] - bmin[1], bmax[2] - bmin[2]
        kb = out_glb.stat().st_size / 1024.0
        print(
            f"[build_env_261_snowscape] wrote {out_glb.name} ({kb:.1f} KB) | "
            f"size=({sx:.2f}, {sy:.2f}, {sz:.2f}) | "
            f"min=({bmin[0]:+.2f},{bmin[1]:+.2f},{bmin[2]:+.2f}) "
            f"max=({bmax[0]:+.2f},{bmax[1]:+.2f},{bmax[2]:+.2f})"
        )


if __name__ == "__main__":
    main()
