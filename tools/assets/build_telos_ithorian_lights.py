#!/usr/bin/env python3
"""
Project Redemption — Brand-New Citadel Station Recessed Star Wars Light-Housing Assemblies
for the `204tel` Ithorian Compound (`204telf` Reception + `204tele` Fountain Court / Sanctuary / Vivarium)
(Blender 4.5 + NumPy, 100% Clean-Room Procedural, `extras.odyssey_z_up = true`, 0% inverted UVs, 0 red backfaces)

Architectural & Lore Direction (3951 BBY Post-Jedi Civil War Brand-New Citadel Station):
  - Frames every single one of the 48 dynamic color-changing vanilla recessed light strips
    (`204telf` mesh52 = 6 strips, `204tele` mesh41 = 42 strips) with a sleek, brand-new
    Ralph McQuarrie / Republic station architectural louvered sconce housing!
  - Preserves an OPEN central diffuser window (`0.115 m` wide x `1.540 m` tall) behind 9 crisp
    downward-angled Star Wars architectural baffle louvers so the engine's live cyan-white <->
    crimson-red alert glow shines brightly and unobstructed into the room!
  - Embeds `-0.020 m` into the wall along `-normal` (zero floating gaps!) and protrudes cleanly
    `+0.045 m` into the room along `+normal` (shallow architectural profile — never blocks doors or walkways).
  - Pure physical metallic PBR (brushed Citadel titanium-silver + dark anodized gunmetal inner reveal
    & louvers + subtle satin Republic bronze micro-accent trim matching the Ithorian planters),
    keeping zero conflicting static emissives so live sanctuary/red-alert lighting dominates cleanly.

Outputs:
  1. pack/models/pr_tel_ith_lights_rec.glb     (6 fixtures in `204telf` room-local coords, `offset=[0,0,0]`)
  2. pack/models/pr_tel_ith_lights_court.glb   (42 fixtures in `204tele` room-local coords, `offset=[0,0,0]`)
  3. Optional hero single-fixture QA GLB (`--single-out PATH`) centered at origin facing `-Y`.

Usage:
  blender --background --python tools/assets/build_telos_ithorian_lights.py -- `
      --strips-json path/to/ithorian_light_strips.json `
      --pack-dir pack `
      --single-out path/to/single_fixture.glb
"""

from __future__ import annotations

import argparse
import json
import math
import sys
import tempfile
from pathlib import Path

import bmesh
import bpy
import numpy as np
from mathutils import Matrix, Vector

_ASSETS_DIR = str(Path(__file__).resolve().parent)
if _ASSETS_DIR not in sys.path:
    sys.path.insert(0, _ASSETS_DIR)

from build_env_pbr_lib import (  # noqa: E402
    brushed_noise,
    clear_scene,
    ensure_positive_uvs,
    export_odyssey_glb,
    fbm,
    height_to_normal,
    make_pbr_mat,
)

DEFAULT_STRIPS_JSON = Path(
    r"C:\Users\Jack\.gemini\antigravity-cli\brain\60e76963-f452-4062-9276-1f13a1d629b9\scratch\ithorian_light_strips.json"
)

# ---------------------------------------------------------------------------
# Brand-New Citadel Station Procedural PBR Material Library (Zero Flat Colors!)
# ---------------------------------------------------------------------------


class CitadelLightMaterialCache:
    """Lazy procedural PBR materials matching brand-new Citadel Station titanium + Ithorian bronze."""

    def __init__(self, tmp_dir: Path):
        self.tmp_dir = tmp_dir
        self._specs: dict[str, dict] = {}
        self._mats: dict[str, bpy.types.Material] = {}
        self._build_specs()

    def reset_for_scene(self) -> None:
        self._mats.clear()

    def get(self, key: str) -> bpy.types.Material:
        if key not in self._mats:
            self._mats[key] = make_pbr_mat(f"pr_ith_light_{key}", self.tmp_dir, **self._specs[key])
        return self._mats[key]

    def _build_specs(self) -> None:
        # 1. Brand-New Brushed Citadel Titanium-Silver (512x512, crisp vertical brushed grain + precision micro-seams)
        S = 512
        yy, xx = np.mgrid[0:S, 0:S].astype(np.float32) / S
        br_v = brushed_noise(S, S, 7101, horiz=False)
        br_h = brushed_noise(S, S, 7109, horiz=True)
        n_fine = fbm(S, S, 7121, octaves=4)

        # Clean architectural machined panel grooves (NOT grimy or rusty!)
        seam_y = np.maximum(
            np.exp(-((yy - 0.25) * S / 1.8) ** 2),
            np.exp(-((yy - 0.75) * S / 1.8) ** 2),
        )
        seam_x = np.exp(-((xx - 0.50) * S / 2.2) ** 2) * 0.55
        seams = np.maximum(seam_y, seam_x)

        # Crisp precision recessed micro-fastener dimples near seams
        fasteners = np.zeros((S, S), dtype=np.float32)
        for fy in (0.215, 0.285, 0.715, 0.785):
            for fx in (0.125, 0.375, 0.625, 0.875):
                d2 = ((xx - fx) * S) ** 2 + ((yy - fy) * S) ** 2
                fasteners = np.maximum(fasteners, np.exp(-d2 / 5.2))

        grain = 0.78 * br_v + 0.22 * br_h
        h_tit = np.clip(0.54 + 0.14 * grain + 0.05 * n_fine - 0.34 * seams - 0.24 * fasteners, 0.05, 0.98)

        # Cool-neutral freshly anodized Citadel titanium-silver (bloom-safe, crisp specular!)
        mod_t = 0.92 + 0.13 * grain + 0.03 * n_fine - 0.20 * seams - 0.13 * fasteners
        tit_alb = np.stack(
            [
                np.clip(0.64 * mod_t, 0.16, 0.77),
                np.clip(0.67 * mod_t, 0.17, 0.80),
                np.clip(0.71 * mod_t, 0.18, 0.83),
            ],
            axis=-1,
        ).astype(np.float32)
        tit_orm = np.stack(
            [
                np.clip(0.98 - 0.36 * seams - 0.22 * fasteners, 0.48, 1.0),  # Occlusion
                np.clip(0.22 + 0.13 * (1.0 - grain) + 0.15 * seams, 0.16, 0.50),  # Roughness (clean satin metal)
                np.clip(0.88 - 0.16 * seams, 0.58, 0.94),  # Metallic
            ],
            axis=-1,
        ).astype(np.float32)
        self._specs["titanium"] = dict(
            albedo=tit_alb,
            normal=height_to_normal(h_tit, strength=2.2),
            orm=tit_orm,
        )

        # 2. Dark Anodized Architectural Gunmetal (512x512, inner reveal channel, sensor bezels & 9 louvers)
        br_g = brushed_noise(S, S, 7207, horiz=True)
        n_g = fbm(S, S, 7213, octaves=4)
        # Subtle precision horizontal micro-fluting along anodized louvers
        rib_g = (0.5 + 0.5 * np.sin(yy * math.tau * 16.0)) * 0.10
        h_gun = np.clip(0.50 + 0.12 * br_g + 0.06 * n_g + rib_g, 0.05, 0.96)
        mod_g = 0.88 + 0.22 * br_g + 0.08 * n_g + 0.06 * rib_g
        gun_alb = np.stack(
            [
                np.clip(0.175 * mod_g, 0.07, 0.30),
                np.clip(0.195 * mod_g, 0.08, 0.33),
                np.clip(0.222 * mod_g, 0.09, 0.36),
            ],
            axis=-1,
        ).astype(np.float32)
        gun_orm = np.stack(
            [
                np.clip(0.92 + 0.08 * n_g, 0.68, 1.0),
                np.clip(0.30 + 0.14 * (1.0 - br_g), 0.20, 0.50),
                np.clip(0.82 + 0.08 * br_g, 0.68, 0.92),
            ],
            axis=-1,
        ).astype(np.float32)
        self._specs["gunmetal"] = dict(
            albedo=gun_alb,
            normal=height_to_normal(h_gun, strength=2.0),
            orm=gun_orm,
        )

        # 3. Satin Republic Champagne-Bronze Micro-Accent Trim (256x256, matches Ithorian planter trim!)
        S2 = 256
        y2, x2 = np.mgrid[0:S2, 0:S2].astype(np.float32) / S2
        br_b = brushed_noise(S2, S2, 7307, horiz=True)
        n_b = fbm(S2, S2, 7321, octaves=4)
        lx, ly = (x2 * 4.0) % 1.0, (y2 * 4.0) % 1.0
        riv = np.clip(1.0 - np.sqrt((lx - 0.5) ** 2 + (ly - 0.5) ** 2) / 0.08, 0.0, 1.0) * (
            (np.abs(y2 - 0.5) < 0.32).astype(np.float32)
        )
        h_brz = np.clip(0.52 + 0.12 * br_b + 0.05 * n_b + 0.18 * riv, 0.05, 0.98)
        brz_alb = np.stack(
            [
                np.clip(0.62 + 0.11 * br_b + 0.04 * riv - 0.04 * (1.0 - n_b), 0.24, 0.76),
                np.clip(0.50 + 0.09 * br_b + 0.03 * riv - 0.03 * (1.0 - n_b), 0.18, 0.64),
                np.clip(0.32 + 0.07 * br_b + 0.02 * riv - 0.02 * (1.0 - n_b), 0.12, 0.44),
            ],
            axis=-1,
        ).astype(np.float32)
        brz_orm = np.stack(
            [
                np.clip(0.94 + 0.06 * n_b, 0.72, 1.0),
                np.clip(0.21 + 0.11 * (1.0 - br_b), 0.15, 0.36),
                np.full((S2, S2), 0.87, dtype=np.float32),
            ],
            axis=-1,
        ).astype(np.float32)
        self._specs["bronze"] = dict(
            albedo=brz_alb,
            normal=height_to_normal(h_brz, strength=1.9),
            orm=brz_orm,
        )


# ---------------------------------------------------------------------------
# Precision Low-Poly Chamfered Architectural BMesh Primitives
# ---------------------------------------------------------------------------


def _merge_sub(dst: bmesh.types.BMesh, src: bmesh.types.BMesh) -> None:
    if len(src.faces) == 0:
        src.free()
        return
    tmp = bpy.data.meshes.new("_tmp_ith_light")
    src.to_mesh(tmp)
    src.free()
    dst.from_mesh(tmp)
    bpy.data.meshes.remove(tmp)


def _assign_local_box_uvs(bm: bmesh.types.BMesh, scale: float = 1.6) -> None:
    """Assigns clean architectural box UVs in fixture-local space and enforces 100% positive UV winding."""
    uv_layer = bm.loops.layers.uv.verify()
    bm.faces.ensure_lookup_table()
    for face in bm.faces:
        n = face.normal
        ax, ay, az = abs(n.x), abs(n.y), abs(n.z)
        for lp in face.loops:
            co = lp.vert.co
            if az >= ax and az >= ay:
                u, v = co.x * scale, co.y * scale
            elif ax >= ay:
                u, v = co.y * scale, co.z * scale
            else:
                u, v = co.x * scale, co.z * scale
            lp[uv_layer].uv = (u, v)
    ensure_positive_uvs(bm)


def add_extruded_z_prism(
    bm: bmesh.types.BMesh,
    pts_xy: list[tuple[float, float]],
    z0: float,
    z1: float,
    cap_bot: bool = True,
    cap_top: bool = True,
    uv_scale: float = 1.5,
) -> None:
    """Closed watertight vertical prism extruded along local Z in [z0, z1] from a CCW 2D XY polygon."""
    assert z1 > z0 and len(pts_xy) >= 3
    sub = bmesh.new()
    bot = [sub.verts.new(Vector((x, y, z0))) for x, y in pts_xy]
    top = [sub.verts.new(Vector((x, y, z1))) for x, y in pts_xy]
    n = len(pts_xy)
    for i in range(n):
        ni = (i + 1) % n
        sub.faces.new((bot[i], bot[ni], top[ni], top[i]))
    if cap_bot:
        sub.faces.new(list(reversed(bot)))
    if cap_top:
        sub.faces.new(top)
    bmesh.ops.recalc_face_normals(sub, faces=sub.faces)
    bmesh.ops.triangulate(sub, faces=sub.faces)
    _assign_local_box_uvs(sub, scale=uv_scale)
    _merge_sub(bm, sub)


def add_extruded_x_prism(
    bm: bmesh.types.BMesh,
    pts_yz: list[tuple[float, float]],
    x0: float,
    x1: float,
    cap_l: bool = True,
    cap_r: bool = True,
    uv_scale: float = 2.0,
) -> None:
    """Extruded horizontal prism along local X in [x0, x1] from a CCW 2D YZ polygon (outward normals verified)."""
    assert x1 > x0 and len(pts_yz) >= 3
    sub = bmesh.new()
    l_ring = [sub.verts.new(Vector((x0, y, z))) for y, z in pts_yz]
    r_ring = [sub.verts.new(Vector((x1, y, z))) for y, z in pts_yz]
    n = len(pts_yz)
    for i in range(n):
        ni = (i + 1) % n
        # Outward quad winding for CCW (y, z) polygon extruded from x0 -> x1
        sub.faces.new((l_ring[i], l_ring[ni], r_ring[ni], r_ring[i]))
    if cap_l:
        sub.faces.new(list(reversed(l_ring)))
    if cap_r:
        sub.faces.new(r_ring)
    if cap_l and cap_r:
        bmesh.ops.recalc_face_normals(sub, faces=sub.faces)
    else:
        # Verify open-ended louver normals strictly face outward from centerline!
        sub.faces.ensure_lookup_table()
        cy = sum(p[0] for p in pts_yz) / n
        cz = sum(p[1] for p in pts_yz) / n
        center_yz = Vector((0.5 * (x0 + x1), cy, cz))
        for f in sub.faces:
            f.normal_update()
            if f.normal.dot(f.calc_center_median() - center_yz) < 0.0:
                f.normal_flip()
    bmesh.ops.triangulate(sub, faces=sub.faces)
    _assign_local_box_uvs(sub, scale=uv_scale)
    _merge_sub(bm, sub)


def add_chamfered_cap_y(
    bm: bmesh.types.BMesh,
    pts_outer_xz: list[tuple[float, float]],
    pts_front_xz: list[tuple[float, float]],
    y_back: float,
    y_shoulder: float,
    y_front: float,
    uv_scale: float = 1.6,
) -> None:
    """Closed watertight 2-tier chamfered architectural end-cap extending from y_back -> y_shoulder -> y_front."""
    n = len(pts_outer_xz)
    assert len(pts_front_xz) == n and n >= 3
    sub = bmesh.new()
    r_bk = [sub.verts.new(Vector((x, y_back, z))) for x, z in pts_outer_xz]
    r_sh = [sub.verts.new(Vector((x, y_shoulder, z))) for x, z in pts_outer_xz]
    r_fr = [sub.verts.new(Vector((x, y_front, z))) for x, z in pts_front_xz]

    for i in range(n):
        ni = (i + 1) % n
        sub.faces.new((r_bk[i], r_bk[ni], r_sh[ni], r_sh[i]))
        sub.faces.new((r_sh[i], r_sh[ni], r_fr[ni], r_fr[i]))
    sub.faces.new(list(reversed(r_bk)))
    sub.faces.new(r_fr)

    bmesh.ops.recalc_face_normals(sub, faces=sub.faces)
    bmesh.ops.triangulate(sub, faces=sub.faces)
    _assign_local_box_uvs(sub, scale=uv_scale)
    _merge_sub(bm, sub)


def add_tapered_y_bezel(
    bm: bmesh.types.BMesh,
    x0: float,
    x1: float,
    z0: float,
    z1: float,
    y_back: float,
    y_front: float,
    inset_x: float = 0.003,
    inset_z: float = 0.0025,
    uv_scale: float = 2.4,
) -> None:
    """Closed 12-tri CNC-chamfered rectangular bezel protruding along +Y with 45-degree sloped walls."""
    sub = bmesh.new()
    bk = [
        sub.verts.new(Vector((x0, y_back, z0))),
        sub.verts.new(Vector((x1, y_back, z0))),
        sub.verts.new(Vector((x1, y_back, z1))),
        sub.verts.new(Vector((x0, y_back, z1))),
    ]
    fr = [
        sub.verts.new(Vector((x0 + inset_x, y_front, z0 + inset_z))),
        sub.verts.new(Vector((x1 - inset_x, y_front, z0 + inset_z))),
        sub.verts.new(Vector((x1 - inset_x, y_front, z1 - inset_z))),
        sub.verts.new(Vector((x0 + inset_x, y_front, z1 - inset_z))),
    ]
    for i in range(4):
        ni = (i + 1) % 4
        sub.faces.new((bk[i], bk[ni], fr[ni], fr[i]))
    sub.faces.new(list(reversed(bk)))
    sub.faces.new(fr)
    bmesh.ops.recalc_face_normals(sub, faces=sub.faces)
    bmesh.ops.triangulate(sub, faces=sub.faces)
    _assign_local_box_uvs(sub, scale=uv_scale)
    _merge_sub(bm, sub)


# ---------------------------------------------------------------------------
# Hero Recessed Star Wars Louvered Sconce Housing Template (Local Space)
# ---------------------------------------------------------------------------
# Local fixture conventions:
#   - X: horizontal width (symmetric around 0, outer width = 0.244 m, open diffuser slit = 0.115 m)
#   - Y: depth along room-facing +normal (back embeds at -0.020 m, front protrudes cleanly to +0.045 m)
#   - Z: vertical offset around strip midpoint z_mid (total height = 1.740 m, [-0.870 .. +0.870],
#        open diffuser slit = 1.540 m, [-0.770 .. +0.770], framing vanilla 1.6016 m strip [-0.8008..+0.8008])


def build_fixture_template_bms() -> dict[str, bmesh.types.BMesh]:
    """Builds the 3 per-material BMesh templates for one recessed Star Wars light-housing fixture (296 tris)."""
    bm_tit = bmesh.new()
    bm_gun = bmesh.new()
    bm_brz = bmesh.new()

    y_back = -0.020
    z_open_h = 0.770   # Open central light slit: 1.540 m tall (covers vanilla ends by ~31 mm top & bottom)
    z_total_h = 0.870  # Total fixture height: 1.740 m (Z = 0.7313 .. 2.4713 m)
    x_open_h = 0.0575  # Open central light slit: 0.115 m wide (frames 0.1258 m vanilla strip cleanly!)

    # -----------------------------------------------------------------------
    # 1. Brushed Citadel Titanium-Silver Left & Right Double-Chamfered Side Jambs (40 tris)
    # -----------------------------------------------------------------------
    # 6-point architectural rail profile: outer 45-deg bevel + crisp inner light-catching chamfer!
    # Sits at Y = -0.020 .. +0.039 m so top & bottom hoods step +5 mm proud for strong McQuarrie depth!
    jamb_r_xy = [
        (0.073, y_back),
        (0.120, y_back),
        (0.120, 0.024),
        (0.105, 0.039),
        (0.077, 0.039),
        (0.073, 0.035),
    ]
    jamb_l_xy = [(-x, y) for x, y in reversed(jamb_r_xy)]
    add_extruded_z_prism(bm_tit, jamb_r_xy, -z_open_h, +z_open_h, uv_scale=1.5)
    add_extruded_z_prism(bm_tit, jamb_l_xy, -z_open_h, +z_open_h, uv_scale=1.5)

    # -----------------------------------------------------------------------
    # 2. Brushed Citadel Titanium-Silver Top & Bottom 6-Point Chamfered End-Caps (64 tris)
    # -----------------------------------------------------------------------
    # Iconic Ralph McQuarrie / Republic beveled brow & chin caps (width 0.244 m, protruding to Y=+0.044 m,
    # stepping +5 mm proud of the +0.039 m vertical side jambs for crisp architectural relief!)
    cap_x_out = 0.122
    cap_z_in = z_open_h - 0.008  # 0.762 m -> overlaps jamb top/bottom cleanly by 8 mm
    cap_z_out = z_total_h        # 0.870 m -> total height 1.740 m
    cap_ch = 0.028               # Crisp 45-degree Star Wars architectural corner chamfer
    inset_side = 0.015
    inset_end = 0.015
    inset_in = 0.006

    # Top end-cap (6-point polygon in XZ)
    top_outer_xz = [
        (-cap_x_out, cap_z_in),
        (+cap_x_out, cap_z_in),
        (+cap_x_out, cap_z_out - cap_ch),
        (+cap_x_out - cap_ch, cap_z_out),
        (-cap_x_out + cap_ch, cap_z_out),
        (-cap_x_out, cap_z_out - cap_ch),
    ]
    top_front_xz = [
        (-(cap_x_out - inset_side), cap_z_in + inset_in),
        (+(cap_x_out - inset_side), cap_z_in + inset_in),
        (+(cap_x_out - inset_side), cap_z_out - cap_ch - inset_end * 0.45),
        (+(cap_x_out - cap_ch - inset_side * 0.45), cap_z_out - inset_end),
        (-(cap_x_out - cap_ch - inset_side * 0.45), cap_z_out - inset_end),
        (-(cap_x_out - inset_side), cap_z_out - cap_ch - inset_end * 0.45),
    ]
    add_chamfered_cap_y(bm_tit, top_outer_xz, top_front_xz, y_back, 0.026, 0.044, uv_scale=1.6)

    # Bottom end-cap (exact vertical mirror around Z=0)
    bot_outer_xz = [(x, -z) for x, z in reversed(top_outer_xz)]
    bot_front_xz = [(x, -z) for x, z in reversed(top_front_xz)]
    add_chamfered_cap_y(bm_tit, bot_outer_xz, bot_front_xz, y_back, 0.026, 0.044, uv_scale=1.6)

    # -----------------------------------------------------------------------
    # 3. Dark Anodized Gunmetal Recessed Inner Reveal Flanges (24 + 16 = 40 tris)
    # -----------------------------------------------------------------------
    # Angled inner reflector bevel framing the exact 0.115 m wide open diffuser slit!
    # Recessed 3 mm behind titanium rail (+0.036 vs +0.039) for crisp dark shadow-reveal depth.
    rev_r_xy = [
        (x_open_h, y_back),
        (0.075, y_back),
        (0.075, 0.036),
        (x_open_h, 0.032),
    ]
    rev_l_xy = [(-x, y) for x, y in reversed(rev_r_xy)]
    add_extruded_z_prism(bm_gun, rev_r_xy, -z_open_h, +z_open_h, uv_scale=1.8)
    add_extruded_z_prism(bm_gun, rev_l_xy, -z_open_h, +z_open_h, uv_scale=1.8)

    # Top & bottom inner dark reveal brow/sill lips (ends buried cleanly inside vertical reveal flanges!)
    brow_top_yz = [
        (y_back, z_open_h - 0.008),
        (0.036, z_open_h - 0.008),
        (0.036, z_open_h + 0.004),
        (y_back, z_open_h + 0.004),
    ]
    brow_bot_yz = [
        (y_back, -(z_open_h + 0.004)),
        (0.036, -(z_open_h + 0.004)),
        (0.036, -(z_open_h - 0.008)),
        (y_back, -(z_open_h - 0.008)),
    ]
    add_extruded_x_prism(bm_gun, brow_top_yz, -0.064, +0.064, cap_l=False, cap_r=False, uv_scale=1.8)
    add_extruded_x_prism(bm_gun, brow_bot_yz, -0.064, +0.064, cap_l=False, cap_r=False, uv_scale=1.8)

    # -----------------------------------------------------------------------
    # 4. Dark Anodized Gunmetal Chamfered Sensor / Status Bezels (24 tris)
    # -----------------------------------------------------------------------
    # CNC-chamfered sloped-wall sensor modules seated on end-cap faces (exact max Y = +0.045 m!)
    add_tapered_y_bezel(bm_gun, -0.052, +0.052, +0.804, +0.832, 0.0415, 0.045, inset_x=0.005, inset_z=0.003)
    add_tapered_y_bezel(bm_gun, -0.052, +0.052, -0.832, -0.804, 0.0415, 0.045, inset_x=0.005, inset_z=0.003)

    # -----------------------------------------------------------------------
    # 5. 9 Crisp Horizontal Star Wars Architectural Baffle Louvers (72 tris)
    # -----------------------------------------------------------------------
    # Spaced evenly across the 1.540 m open channel (10 open glowing bays, >91% unobstructed light!).
    # Back sits at Y=+0.021 m (clears even the thickest 0.0356 m vanilla strip at +0.0178 m by +3.2 mm!).
    # Front sits at Y=+0.034 m (recessed cleanly inside the +0.036 m gunmetal reveal & +0.039 m titanium rail!).
    # Left & right ends (X=+-0.062) embed 4.5 mm inside solid dark gunmetal reveal flanges (0 exposed ends!).
    n_louvers = 9
    pitch = (2.0 * z_open_h) / (n_louvers + 1)
    for k in range(1, n_louvers + 1):
        zk = -z_open_h + k * pitch
        # Downward-tilted (~18 deg) machined wedge airfoil blade (CCW in YZ!)
        slat_yz = [
            (0.021, zk - 0.0018),
            (0.034, zk - 0.0058),
            (0.034, zk + 0.0028),
            (0.021, zk + 0.0076),
        ]
        add_extruded_x_prism(bm_gun, slat_yz, -0.062, +0.062, cap_l=False, cap_r=False, uv_scale=2.4)

    # -----------------------------------------------------------------------
    # 6. Satin Republic Champagne-Bronze Micro-Accent Trim (matching Ithorian Planters!) (56 tris)
    # -----------------------------------------------------------------------
    # 6a. Sleek chamfered horizontal champagne-bronze accent inlay bars on top & bottom hoods (24 tris)
    add_tapered_y_bezel(bm_brz, -0.076, +0.076, +0.781, +0.791, 0.042, 0.045, inset_x=0.003, inset_z=0.0015)
    add_tapered_y_bezel(bm_brz, -0.076, +0.076, -0.791, -0.781, 0.042, 0.045, inset_x=0.003, inset_z=0.0015)

    # 6b. Sleek 2.4 cm machined champagne-bronze mid-waist architectural clasp ribs (32 tris)
    collar_r_xy = [
        (0.092, y_back + 0.002),
        (0.123, y_back + 0.002),
        (0.123, 0.025),
        (0.106, 0.042),
        (0.092, 0.042),
    ]
    collar_l_xy = [(-x, y) for x, y in reversed(collar_r_xy)]
    add_extruded_z_prism(bm_brz, collar_r_xy, -0.012, +0.012, uv_scale=2.5)
    add_extruded_z_prism(bm_brz, collar_l_xy, -0.012, +0.012, uv_scale=2.5)

    return {"titanium": bm_tit, "gunmetal": bm_gun, "bronze": bm_brz}


def _verify_fixture_template(tmpls: dict[str, bmesh.types.BMesh]) -> dict[str, int]:
    """Strict self-check on geometry quality, open window, protrusion bounds, and UV winding."""
    total_tris = 0
    min_x = min_y = min_z = 1e9
    max_x = max_y = max_z = -1e9
    inv_uv = 0
    degen = 0

    for mat_key, bm in tmpls.items():
        uv_layer = bm.loops.layers.uv.active
        assert uv_layer is not None, f"Missing UV layer on {mat_key}"
        for v in bm.verts:
            min_x, max_x = min(min_x, v.co.x), max(max_x, v.co.x)
            min_y, max_y = min(min_y, v.co.y), max(max_y, v.co.y)
            min_z, max_z = min(min_z, v.co.z), max(max_z, v.co.z)
        for f in bm.faces:
            total_tris += 1
            if f.calc_area() < 1e-8:
                degen += 1
            loops = list(f.loops)
            area2 = 0.0
            for i in range(len(loops)):
                u0, v0 = loops[i][uv_layer].uv
                u1, v1 = loops[(i + 1) % len(loops)][uv_layer].uv
                area2 += u0 * v1 - u1 * v0
            if area2 < -1e-9:
                inv_uv += 1
            # Verify NOTHING in the open window slit sits behind Y = +0.020 m (no opaque backplate covering strip!)
            fc = f.calc_center_median()
            if abs(fc.x) < 0.055 and abs(fc.z) < 0.755:
                assert fc.y >= 0.020, (
                    f"[{mat_key}] Face center {tuple(fc)} blocks open diffuser channel behind louvers!"
                )

    assert degen == 0, f"Found {degen} degenerate faces in fixture template!"
    assert inv_uv == 0, f"Found {inv_uv} inverted UV faces in fixture template!"
    assert abs(min_y - (-0.020)) < 1e-4, f"Expected min_y=-0.020, got {min_y}"
    assert abs(max_y - 0.045) < 1e-4, f"Expected max_y=+0.045, got {max_y}"
    assert abs((max_z - min_z) - 1.740) < 1e-4, f"Expected height=1.740, got {max_z - min_z}"

    print(
        f"  [TEMPLATE QA PASS] tris/fixture={total_tris} | degen=0 | inv_uv=0 | "
        f"W={max_x - min_x:.4f}m D=[{min_y:+.4f}..{max_y:+.4f}]m H={max_z - min_z:.4f}m"
    )
    return {"tris_per_fixture": total_tris}


def _stamp_template(
    dst: bmesh.types.BMesh,
    src: bmesh.types.BMesh,
    mat4: Matrix,
) -> None:
    """Clones pre-triangulated, UV-verified template BMesh into dst with a rigid +Z-rotation + translation."""
    tmp = bpy.data.meshes.new("_tmp_stamp")
    src.to_mesh(tmp)
    sub = bmesh.new()
    sub.from_mesh(tmp)
    bpy.data.meshes.remove(tmp)
    bmesh.ops.transform(sub, matrix=mat4, verts=sub.verts)
    _merge_sub(dst, sub)


def _fixture_matrix(cx: float, cy: float, z0: float, z1: float, nx: float, ny: float) -> Matrix:
    """Computes rigid det=+1 transform mapping local +Y -> (nx, ny, 0) and local Z=0 -> (z0+z1)/2."""
    nlen = math.hypot(nx, ny)
    assert nlen > 1e-5, f"Degenerate normal ({nx}, {ny})"
    unx, uny = nx / nlen, ny / nlen
    theta = math.atan2(-unx, uny)
    # Sanity-check exact forward vector mapping
    rot = Matrix.Rotation(theta, 4, "Z")
    fwd = rot @ Vector((0.0, 1.0, 0.0))
    assert abs(fwd.x - unx) < 1e-5 and abs(fwd.y - uny) < 1e-5, (
        f"Rotation mismatch: fwd=({fwd.x},{fwd.y}) vs normal=({unx},{uny})"
    )
    z_mid = 0.5 * (z0 + z1)
    return Matrix.Translation(Vector((cx, cy, z_mid))) @ rot


def _finalize_material_objs(
    prefix: str,
    bms: dict[str, bmesh.types.BMesh],
    cache: CitadelLightMaterialCache,
) -> list[bpy.types.Object]:
    objs: list[bpy.types.Object] = []
    for key in ("titanium", "gunmetal", "bronze"):
        bm = bms[key]
        if len(bm.faces) == 0:
            bm.free()
            continue
        mesh = bpy.data.meshes.new(f"{prefix}_{key}")
        bm.to_mesh(mesh)
        bm.free()
        mesh.polygons.foreach_set("use_smooth", [False] * len(mesh.polygons))
        mesh.materials.append(cache.get(key))
        obj = bpy.data.objects.new(f"{prefix}_{key}", mesh)
        bpy.context.scene.collection.objects.link(obj)
        objs.append(obj)
    return objs


def build_assembly_glb(
    stem: str,
    strips: list[dict],
    tmpls: dict[str, bmesh.types.BMesh],
    cache: CitadelLightMaterialCache,
    out_glb: Path,
    target_min_z: float | None = None,
) -> dict:
    clear_scene()
    cache.reset_for_scene()

    acc = {"titanium": bmesh.new(), "gunmetal": bmesh.new(), "bronze": bmesh.new()}
    for st in strips:
        cx, cy, z0, z1 = st["room_local"]
        nx, ny = st["normal"]
        m = _fixture_matrix(cx, cy, z0, z1, nx, ny)
        for key in ("titanium", "gunmetal", "bronze"):
            _stamp_template(acc[key], tmpls[key], m)

    tri_count = sum(len(bm.faces) for bm in acc.values())
    vert_count = sum(len(bm.verts) for bm in acc.values())
    objs = _finalize_material_objs(stem, acc, cache)
    bmin, bmax = export_odyssey_glb(objs, out_glb, target_min_z=target_min_z)
    kb = out_glb.stat().st_size / 1024.0
    print(
        f"  wrote {out_glb.name:30s} | fixtures={len(strips):2d} | tris={tri_count:6d} | "
        f"verts={vert_count:6d} | {kb:6.1f} KB | "
        f"min=({bmin[0]:+7.3f},{bmin[1]:+7.3f},{bmin[2]:+6.3f}) "
        f"max=({bmax[0]:+7.3f},{bmax[1]:+7.3f},{bmax[2]:+6.3f})"
    )
    return {
        "file": str(out_glb),
        "fixtures": len(strips),
        "tris": tri_count,
        "verts": vert_count,
        "kb": round(kb, 1),
        "min": [round(x, 4) for x in bmin],
        "max": [round(x, 4) for x in bmax],
    }


def parse_args(argv: list[str]) -> argparse.Namespace:
    if "--" in argv:
        argv = argv[argv.index("--") + 1 :]
    else:
        argv = []
    p = argparse.ArgumentParser(description="Build 204tel Ithorian Compound recessed Star Wars light housings.")
    p.add_argument("--strips-json", type=Path, default=DEFAULT_STRIPS_JSON)
    p.add_argument("--pack-dir", type=Path, default=Path("pack"))
    p.add_argument("--single-out", type=Path, default=None, help="Optional single-fixture hero QA GLB path.")
    return p.parse_args(argv)


def main() -> None:
    args = parse_args(sys.argv)
    strips_data = json.loads(args.strips_json.read_text(encoding="utf-8"))
    rec_strips = strips_data["204telf"]
    court_strips = strips_data["204tele"]
    assert len(rec_strips) == 6, f"Expected 6 strips in 204telf, got {len(rec_strips)}"
    assert len(court_strips) == 42, f"Expected 42 strips in 204tele, got {len(court_strips)}"

    models_dir = args.pack_dir / "models"
    models_dir.mkdir(parents=True, exist_ok=True)

    with tempfile.TemporaryDirectory(prefix="pr_ith_lights_") as tmp_str:
        cache = CitadelLightMaterialCache(Path(tmp_str))
        tmpls = build_fixture_template_bms()
        _verify_fixture_template(tmpls)

        # 1. `204telf` Reception (6 fixtures in exact `204telf` room-local coords)
        build_assembly_glb(
            "pr_tel_ith_lights_rec",
            rec_strips,
            tmpls,
            cache,
            models_dir / "pr_tel_ith_lights_rec.glb",
            target_min_z=None,
        )

        # 2. `204tele` Fountain Court / Chodo Sanctuary / Vivarium (42 fixtures in exact `204tele` room-local coords)
        build_assembly_glb(
            "pr_tel_ith_lights_court",
            court_strips,
            tmpls,
            cache,
            models_dir / "pr_tel_ith_lights_court.glb",
            target_min_z=None,
        )

        # 3. Optional single-fixture hero QA close-up GLB facing KOTOR front (-Y), grounded at Z=0
        if args.single_out is not None:
            hero_strip = [
                {
                    "room_local": [0.0, 0.0, 0.8005, 2.4021],
                    "normal": [0.0, -1.0],
                }
            ]
            build_assembly_glb(
                "pr_tel_ith_light_single",
                hero_strip,
                tmpls,
                cache,
                args.single_out,
                target_min_z=0.0,
            )

        for bm in tmpls.values():
            bm.free()

    print("\n--- Exact `pack/env_models.toml` snippet (DO NOT auto-edit; review & merge) ---")
    print(
        """[[room_replacements]]
resref = "pr_tel_ith_lights_rec"
file = "models/pr_tel_ith_lights_rec.glb"
modules = ["204tel"]
room = "204telf"
hide_nodes = []
offset = [0.0, 0.0, 0.0]
yaw_deg = 0.0

[[room_replacements]]
resref = "pr_tel_ith_lights_court"
file = "models/pr_tel_ith_lights_court.glb"
modules = ["204tel"]
room = "204tele"
hide_nodes = []
offset = [0.0, 0.0, 0.0]
yaw_deg = 0.0"""
    )


if __name__ == "__main__":
    main()
