#!/usr/bin/env python3
"""
Project Redemption -- Wave 7 Track 5: 207tel Secret Sliding Cantina Bookcase Door
Clean-room Blender 4.5 + NumPy generator for `pack/models/pr_tel_dojo_bookcase.glb`.

Exact Geometry Contract (aligned 1:1 with `pr_tel_ring_room.glb` & `207tel_1.mdl`):
  - Dimensions: 2.86 m wide (X in [-1.43..+1.43]) x 0.42 m deep (Y in [-0.21..+0.21])
    x 2.52 m tall (Z in [0.00..2.52]), grounded at exact min_z = 0.000 m.
  - Front (-Y) faces into the 207tel Swoop Lounge as an ordinary lived-in Citadel
    cantina holo-archive / datapad & relic bookcase filled with Corellian ledgers,
    datapads, bottles, and a miniature brass swoop trophy.
  - Rear (+Y) faces into the underground Fight Dojo Lobby/Gym with reinforced dark
    durasteel vault backing plates, horizontal lock bars, and subtle concealed slide
    track rollers along Z = 0.00..0.06 m.
  - Budget <= 6,000 tris, 0.0% inverted UVs, 0 degenerate tris, 0 red backfaces,
    100% AO+Normal+ORM POT textures <= 512px, bloom-safe emissives <= 0.68,
    extras.odyssey_z_up = true, Canon Aurebesh only (zero English text).

Usage:
  "C:\\Program Files\\Blender Foundation\\Blender 4.5\\blender.exe" --background -t 4 --python tools/assets/build_telos_dojo_bookcase.py -- --pack-dir pack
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
from mathutils import Euler, Matrix, Vector

_ASSETS_DIR = str(Path(__file__).resolve().parent)
if _ASSETS_DIR not in sys.path:
    sys.path.insert(0, _ASSETS_DIR)

from build_env_pbr_lib import (  # noqa: E402
    add_beveled_box,
    add_cylinder,
    add_lathe,
    add_octa_prism,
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


def _build_materials(tmp_dir: Path) -> dict[str, bpy.types.Material]:
    S = 512
    yy, xx = np.mgrid[0:S, 0:S].astype(np.float32) / S
    n1 = fbm(S, S, 7051, 5)
    n2 = fbm(S, S, 7057, 4)
    br_h = brushed_noise(S, S, 7069, horiz=True)
    br_v = brushed_noise(S, S, 7079, horiz=False)

    mats: dict[str, bpy.types.Material] = {}

    # 1. Dark Oiled Telos Hardwood Cabinet Carcass (matte weathered walnut/cedar)
    grain = np.sin(xx * math.tau * 24.0 + n1 * 5.2) * 0.5 + 0.5
    plank = (np.abs((xx * 4.0) % 1.0 - 0.5) > 0.486).astype(np.float32)
    h_wd = np.clip(0.54 + 0.16 * grain + 0.10 * br_v - 0.34 * plank, 0.0, 1.0)
    wd_rgb = np.stack([
        0.21 + 0.08 * grain + 0.04 * br_v - 0.06 * plank,
        0.13 + 0.05 * grain + 0.03 * br_v - 0.04 * plank,
        0.085 + 0.03 * grain + 0.02 * br_v - 0.03 * plank,
    ], axis=-1)
    wd_orm = np.stack([
        np.clip(0.92 - 0.38 * plank - 0.12 * (1.0 - n1), 0.40, 1.0),
        np.clip(0.62 + 0.18 * (1.0 - grain) + 0.10 * plank, 0.42, 0.90),
        np.full((S, S), 0.03, dtype=np.float32),
    ], axis=-1)
    mats["wood"] = make_pbr_mat(
        "pr_bk_telos_wood", tmp_dir,
        np.clip(wd_rgb, 0.0, 1.0).astype(np.float32),
        normal=height_to_normal(h_wd, 2.4), orm=wd_orm,
    )

    # 2. Recessed Dark Backing & Concealed Vault Steel (gunmetal armored back + hidden slider track)
    seam_x = (np.abs((xx * 2.0) % 1.0 - 0.5) > 0.488).astype(np.float32)
    seam_y = (np.abs((yy * 2.0) % 1.0 - 0.5) > 0.488).astype(np.float32)
    seams = np.maximum(seam_x, seam_y)
    h_st = np.clip(0.54 + 0.12 * br_h + 0.10 * n1 - 0.36 * seams, 0.0, 1.0)
    st_rgb = np.stack([
        0.14 + 0.07 * br_h + 0.04 * n1 - 0.05 * seams,
        0.15 + 0.07 * br_h + 0.04 * n1 - 0.05 * seams,
        0.165 + 0.08 * br_h + 0.04 * n1 - 0.04 * seams,
    ], axis=-1)
    st_orm = np.stack([
        np.clip(0.90 - 0.36 * seams - 0.10 * (1.0 - n2), 0.38, 1.0),
        np.clip(0.38 + 0.20 * (1.0 - br_h) + 0.12 * seams, 0.22, 0.82),
        np.clip(0.78 - 0.18 * seams, 0.44, 0.92),
    ], axis=-1)
    mats["steel"] = make_pbr_mat(
        "pr_bk_vault_steel", tmp_dir,
        np.clip(st_rgb, 0.0, 1.0).astype(np.float32),
        normal=height_to_normal(h_st, 2.4), orm=st_orm,
    )

    # 3. Tarnished Citadel Antique Brass / Bronze Trim & Swoop Trophy
    h_br = np.clip(0.52 + 0.16 * br_h + 0.10 * n2, 0.0, 1.0)
    br_rgb = np.stack([
        0.60 + 0.14 * br_h - 0.10 * (1.0 - n1),
        0.44 + 0.11 * br_h - 0.08 * (1.0 - n1),
        0.21 + 0.06 * br_h - 0.05 * (1.0 - n1),
    ], axis=-1)
    br_orm = np.stack([
        np.clip(0.88 + 0.12 * n1, 0.50, 1.0),
        np.clip(0.28 + 0.22 * (1.0 - br_h), 0.16, 0.60),
        np.full((S, S), 0.86, dtype=np.float32),
    ], axis=-1)
    mats["bronze"] = make_pbr_mat(
        "pr_bk_antique_bronze", tmp_dir,
        np.clip(br_rgb, 0.0, 1.0).astype(np.float32),
        normal=height_to_normal(h_br, 2.0), orm=br_orm,
    )

    # 4-6. Weathered Leather-Bound Corellian Ledgers (3 rich matte colors with gold spine bands!)
    def make_leather_mat(mname: str, base_rgb: tuple[float, float, float], seed: int) -> bpy.types.Material:
        nl = fbm(S, S, seed, 5)
        band = ((np.abs(yy - 0.22) < 0.025) | (np.abs(yy - 0.78) < 0.025)).astype(np.float32)
        h_l = np.clip(0.50 + 0.18 * nl + 0.22 * band, 0.0, 1.0)
        rgb = np.stack([
            base_rgb[0] * (0.82 + 0.30 * nl) * (1.0 - band) + 0.56 * band,
            base_rgb[1] * (0.82 + 0.30 * nl) * (1.0 - band) + 0.42 * band,
            base_rgb[2] * (0.82 + 0.30 * nl) * (1.0 - band) + 0.18 * band,
        ], axis=-1)
        orm = np.stack([
            np.clip(0.86 + 0.14 * nl, 0.48, 1.0),
            np.clip(0.76 - 0.36 * band + 0.14 * (1.0 - nl), 0.32, 0.94),
            np.clip(0.04 + 0.72 * band, 0.02, 0.84),
        ], axis=-1)
        return make_pbr_mat(
            mname, tmp_dir,
            np.clip(rgb, 0.0, 1.0).astype(np.float32),
            normal=height_to_normal(h_l, 2.2), orm=orm,
        )

    mats["book_crimson"] = make_leather_mat("pr_bk_ledger_crimson", (0.34, 0.11, 0.09), 7101)
    mats["book_slate"] = make_leather_mat("pr_bk_ledger_slate", (0.14, 0.20, 0.26), 7109)
    mats["book_ochre"] = make_leather_mat("pr_bk_ledger_ochre", (0.40, 0.30, 0.17), 7121)

    # 7. Dusty Dark Amber Cantina Glass Bottles (opaque glazed dark amber/olive bottle)
    h_gl = np.clip(0.50 + 0.10 * n2 + 0.08 * br_v, 0.0, 1.0)
    gl_rgb = np.stack([
        0.24 + 0.08 * n2,
        0.16 + 0.06 * n2,
        0.07 + 0.03 * n2,
    ], axis=-1)
    gl_orm = np.stack([
        np.clip(0.90 + 0.10 * n1, 0.56, 1.0),
        np.clip(0.24 + 0.14 * n2, 0.16, 0.48),
        np.full((S, S), 0.12, dtype=np.float32),
    ], axis=-1)
    mats["bottle"] = make_pbr_mat(
        "pr_bk_amber_bottle", tmp_dir,
        np.clip(gl_rgb, 0.0, 1.0).astype(np.float32),
        normal=height_to_normal(h_gl, 1.5), orm=gl_orm,
    )

    # 8. Dim Amber Datapad / Holo-Archive Screen (Canon Aurebesh, bloom-safe <= 0.66, AO+Normal!)
    E = 256
    ye, xe = np.mgrid[0:E, 0:E].astype(np.float32) / E
    v_up = 1.0 - ye
    ne = fbm(E, E, 7201, 4)
    scan = 0.86 + 0.14 * np.sin(v_up * math.tau * 48.0)
    bdr = ((xe < 0.06) | (xe > 0.94) | (v_up < 0.06) | (v_up > 0.94)).astype(np.float32)
    aur_a = render_aurebesh_text(E, E, "TELOS", 0.14, 0.86, 0.58, 0.78, stroke=0.014)
    aur_b = render_aurebesh_text(E, E, "LOG 4", 0.14, 0.86, 0.24, 0.44, stroke=0.014)
    gl_m = np.clip(aur_a + aur_b + bdr * 0.65, 0.0, 1.0)
    em_rgb = np.clip(np.stack([
        (0.08 + 0.66 * gl_m) * scan,
        (0.05 + 0.40 * gl_m) * scan,
        (0.02 + 0.12 * gl_m) * scan,
    ], axis=-1), 0.0, 0.72).astype(np.float32)
    em_orm = np.stack([
        np.full((E, E), 0.94, dtype=np.float32),
        np.clip(0.30 + 0.12 * ne, 0.20, 0.50),
        np.full((E, E), 0.08, dtype=np.float32),
    ], axis=-1)
    mats["datapad_em"] = make_pbr_mat(
        "pr_bk_datapad_screen", tmp_dir,
        em_rgb,
        normal=height_to_normal(np.clip(0.5 + 0.10 * ne, 0.0, 1.0), 1.2),
        orm=em_orm,
        emissive=em_rgb,
        emissive_strength=0.64,
    )

    return mats


def _add_lean_box(
    bm: bmesh.types.BMesh,
    center: tuple[float, float, float],
    size: tuple[float, float, float],
    rot_xyz: tuple[float, float, float] = (0.0, 0.0, 0.0),
    uv_scale: float = 1.6,
) -> None:
    """Adds a crisp 12-tri manifold box (outward normals, positive UVs) for lean shelf books/strips."""
    sub = bmesh.new()
    bmesh.ops.create_cube(sub, size=1.0)
    bmesh.ops.scale(sub, vec=Vector(size), verts=sub.verts)
    m = Matrix.Translation(Vector(center)) @ Euler(rot_xyz, "XYZ").to_matrix().to_4x4()
    bmesh.ops.transform(sub, matrix=m, verts=sub.verts)
    bmesh.ops.recalc_face_normals(sub, faces=sub.faces)
    auto_box_uv(sub, scale=uv_scale)
    ensure_positive_uvs(sub)
    tmp = bpy.data.meshes.new("_tmp_lean_box")
    sub.to_mesh(tmp)
    sub.free()
    bm.from_mesh(tmp)
    bpy.data.meshes.remove(tmp)


def build_dojo_bookcase(mats: dict[str, bpy.types.Material]) -> list[bpy.types.Object]:
    bm_wd = bmesh.new()
    bm_st = bmesh.new()
    bm_br = bmesh.new()
    bm_bc = bmesh.new()
    bm_bs = bmesh.new()
    bm_bo = bmesh.new()
    bm_bt = bmesh.new()
    bm_em = bmesh.new()

    # =========================================================================
    # 1. CONCEALED BOTTOM STEEL SLIDER TRACK & HEAVY ARMORED VAULT BACKPLATE
    #    Total width = 2.86 m (X in [-1.43..+1.43]), depth = 0.42 m (Y in [-0.21..+0.21]),
    #    height = 2.52 m (Z in [0.00..2.52]), front facing -Y into 207tel Swoop Lounge!
    # =========================================================================
    # Low recessed steel sliding rail skirt + 4 subtle steel guide rollers at Z = 0.00..0.06
    add_beveled_box(bm_st, (0.0, 0.02, 0.03), (2.82, 0.36, 0.06), bevel=0.006, segs=1)
    for rx in (-1.18, -0.42, 0.42, 1.18):
        add_cylinder(bm_br, (rx, 0.16, 0.035), 0.032, 0.032, 0.04, segs=10, rot_xyz=(math.pi * 0.5, 0.0, 0.0))

    # Solid reinforced dark steel vault backplate (`Y in [+0.14..+0.205]`, `Z = 0.06..2.48`)
    # Completely blocks light leaks and displays industrial vault cross-bars on the +Y Dojo side!
    add_beveled_box(bm_st, (0.0, 0.172, 1.27), (2.82, 0.065, 2.42), bevel=0.008, segs=1)
    # Rear (+Y Dojo side) reinforced sliding-door vault braces & recessed pull-handle bar
    for bz in (0.48, 1.28, 2.08):
        add_beveled_box(bm_st, (0.0, 0.202, bz), (2.68, 0.028, 0.09), bevel=0.006, segs=1)
    for bx in (-1.10, 0.0, 1.10):
        add_beveled_box(bm_st, (bx, 0.202, 1.28), (0.09, 0.024, 2.26), bevel=0.006, segs=1)
    # Rear bronze manual release bar handle (+Y face)
    add_tube_between(bm_br, (-0.28, 0.228, 1.16), (0.28, 0.228, 1.16), 0.018, segs=8)
    for sx in (-0.26, 0.26):
        add_beveled_box(bm_br, (sx, 0.212, 1.16), (0.045, 0.04, 0.08), bevel=0.005, segs=1)

    # =========================================================================
    # 2. CARVED CITADEL WOODEN BOOKCASE CARCASS, LOWER CUPBOARD & CROWN CORNICE
    # =========================================================================
    # Lower wooden plinth trim & twin-panel closed cantina storage cupboard (`Z = 0.06..0.58`)
    add_beveled_box(bm_wd, (0.0, -0.02, 0.32), (2.84, 0.36, 0.52), bevel=0.010, segs=1)
    # 4 recessed cupboard door panels across the front (-Y) lower base + antique bronze pulls
    for cx in (-1.02, -0.34, 0.34, 1.02):
        _add_lean_box(bm_wd, (cx, -0.195, 0.32), (0.58, 0.032, 0.40))
        _add_lean_box(bm_br, (cx, -0.212, 0.32), (0.50, 0.012, 0.32))
        _add_lean_box(bm_wd, (cx, -0.214, 0.32), (0.44, 0.016, 0.26))
        # Bronze cupboard knob/pull
        pull_x = cx + (0.16 if cx in (-1.02, 0.34) else -0.16)
        add_cylinder(bm_br, (pull_x, -0.228, 0.34), 0.018, 0.014, 0.032, segs=8, rot_xyz=(math.pi * 0.5, 0.0, 0.0))

    # Left & Right outer fluted wood pilasters + 2 interior vertical bay dividers (3 wide shelf bays!)
    for px, pw in ((-1.37, 0.12), (-0.46, 0.075), (0.46, 0.075), (1.37, 0.12)):
        add_beveled_box(bm_wd, (px, -0.01, 1.50), (pw, 0.36, 1.88), bevel=0.008, segs=1)
        # Front inlaid bronze vertical fluted accent strip
        _add_lean_box(bm_br, (px, -0.195, 1.50), (pw * 0.34, 0.018, 1.78))

    # 4 thick horizontal shelves (`Z = 0.58, 1.04, 1.50, 1.96`) + sculpted stepped crown cornice (`Z = 2.40..2.52`)
    shelf_zs = (0.58, 1.04, 1.50, 1.96)
    for sz in shelf_zs:
        _add_lean_box(bm_wd, (0.0, -0.01, sz), (2.78, 0.35, 0.044), uv_scale=0.6)
        _add_lean_box(bm_br, (0.0, -0.186, sz), (2.74, 0.016, 0.016))
    # Stepped architectural top cornice cap (meets Z = 2.52 cleanly!)
    add_beveled_box(bm_wd, (0.0, -0.01, 2.43), (2.82, 0.38, 0.08), bevel=0.008, segs=1)
    add_beveled_box(bm_wd, (0.0, -0.02, 2.495), (2.86, 0.42, 0.05), bevel=0.008, segs=1)
    _add_lean_box(bm_br, (0.0, -0.214, 2.455), (2.80, 0.020, 0.026))

    # =========================================================================
    # 3. CURATED 3951 BBY SHELF DRESSING (Corellian Ledgers, Datapads,
    #    Dusty Bottles, Brass Miniature Swoop Trophy & Secret Trigger Tome!)
    # =========================================================================
    book_bms = (bm_bc, bm_bs, bm_bo)

    def add_book_row(
        x_start: float, z_shelf: float, specs: list[tuple[float, float, float, int, float]]
    ) -> None:
        """Places a row of upright/tilted leather-bound Corellian ledgers on `z_shelf`."""
        cur_x = x_start
        for w_b, d_b, h_b, c_idx, tilt_y in specs:
            bm_t = book_bms[c_idx % 3]
            cx = cur_x + w_b * 0.5
            cy = -0.02 + (0.03 if abs(tilt_y) > 0.01 else 0.0)
            cz = z_shelf + 0.022 + h_b * 0.5
            _add_lean_box(bm_t, (cx, cy, cz), (w_b, d_b, h_b), rot_xyz=(0.0, tilt_y, 0.0), uv_scale=2.2)
            cur_x += w_b + 0.008

    # --- SHELF 1 (Z = 0.58): Left Bay = tall archive ledgers; Center = datapad stack; Right = dusty cantina bottles ---
    add_book_row(-1.26, 0.58, [
        (0.052, 0.24, 0.34, 0, 0.0), (0.046, 0.23, 0.31, 1, 0.0),
        (0.058, 0.24, 0.35, 2, 0.0), (0.044, 0.22, 0.29, 0, 0.0),
        (0.050, 0.24, 0.33, 1, 0.0), (0.054, 0.23, 0.32, 2, 0.0),
        (0.048, 0.24, 0.30, 0, 0.0), (0.052, 0.23, 0.34, 1, 0.14),
    ])
    # Horizontal stacked thick ledgers + datapad pile in Center Bay
    add_beveled_box(bm_bo, (-0.18, -0.02, 0.635), (0.34, 0.25, 0.062), bevel=0.005, segs=1, rot_xyz=(0.0, 0.0, 0.05))
    add_beveled_box(bm_bc, (-0.16, -0.02, 0.695), (0.30, 0.23, 0.056), bevel=0.005, segs=1, rot_xyz=(0.0, 0.0, -0.08))
    add_beveled_box(bm_st, (0.20, -0.03, 0.625), (0.22, 0.28, 0.042), bevel=0.006, segs=1, rot_xyz=(0.0, 0.0, 0.10))
    add_beveled_box(bm_st, (0.21, -0.03, 0.668), (0.20, 0.26, 0.038), bevel=0.006, segs=1, rot_xyz=(0.0, 0.0, -0.06))
    # Right Bay: 3 dusty dark-amber Corellian spiced-ale bottles + 2 bronze tumblers
    bot_prof = [(0.044, 0.0), (0.048, 0.02), (0.048, 0.17), (0.024, 0.23), (0.017, 0.30), (0.021, 0.315), (0.015, 0.32)]
    for bx, by, sc in ((0.68, -0.03, 1.0), (0.82, 0.02, 0.92), (0.95, -0.04, 1.06)):
        add_lathe(bm_bt, [(r * sc, z * sc) for r, z in bot_prof], segs=12, center=(bx, by, 0.602))
    for tx in (1.12, 1.22):
        add_cylinder(bm_br, (tx, -0.05, 0.652), 0.028, 0.034, 0.10, segs=10)

    # --- SHELF 2 (Z = 1.04): Left = relic holo-box + books; Center = Brass Miniature Swoop Trophy!; Right = Secret Pull-Trigger Tome! ---
    # Old Republic ornate bronze-bound cantina relic box with subtle dim amber inlay
    add_octa_prism(bm_st, (-1.04, -0.02, 1.19), (0.26, 0.24), 0.25, chamfer=0.22, bevel=0.008)
    add_octa_prism(bm_br, (-1.04, -0.02, 1.32), (0.28, 0.26), 0.03, chamfer=0.22, bevel=0.004)
    add_beveled_box(bm_em, (-1.04, -0.142, 1.19), (0.10, 0.012, 0.10), bevel=0.002, segs=1)
    add_book_row(-0.82, 1.04, [
        (0.050, 0.23, 0.32, 1, 0.0), (0.046, 0.24, 0.34, 0, 0.0),
        (0.054, 0.22, 0.30, 2, 0.0), (0.048, 0.24, 0.33, 1, 0.0),
    ])
    # Center Bay: Miniature Cast-Bronze Swoop Bike Racing Trophy on dark stepped plinth!
    add_octa_prism(bm_st, (0.0, -0.02, 1.10), (0.34, 0.22), 0.075, chamfer=0.22, bevel=0.006)
    add_cylinder(bm_br, (0.0, -0.02, 1.19), 0.026, 0.020, 0.11, segs=10)
    # Sculpted miniature swoop silhouette mounted atop trophy stem (angled dynamically along X!)
    add_beveled_box(bm_br, (-0.02, -0.02, 1.27), (0.32, 0.09, 0.065), bevel=0.008, segs=1, rot_xyz=(0.0, -0.08, 0.0))
    add_tube_between(bm_br, (0.08, -0.05, 1.28), (0.24, -0.05, 1.30), 0.015, segs=8, r1=0.009)
    add_tube_between(bm_br, (0.08, 0.01, 1.28), (0.24, 0.01, 1.30), 0.015, segs=8, r1=0.009)
    add_beveled_box(bm_br, (0.22, -0.02, 1.29), (0.07, 0.13, 0.03), bevel=0.004, segs=1)
    add_cylinder(bm_br, (-0.17, -0.02, 1.25), 0.036, 0.028, 0.09, segs=10, rot_xyz=(0.0, math.pi * 0.5, 0.0))
    # Right Bay: Upright Corellian ledgers with ONE slightly pulled-out tilted secret trigger book!
    add_book_row(0.56, 1.04, [
        (0.050, 0.24, 0.34, 2, 0.0), (0.054, 0.24, 0.35, 0, 0.0),
        (0.048, 0.23, 0.31, 1, 0.0), (0.056, 0.24, 0.34, 2, 0.0),
        (0.046, 0.23, 0.30, 1, 0.0), (0.052, 0.24, 0.33, 0, 0.0),
    ])
    # Slightly pulled-forward secret latch tome (subtle storytelling cue!)
    add_beveled_box(bm_bc, (1.06, -0.095, 1.23), (0.062, 0.25, 0.35), bevel=0.005, segs=1, rot_xyz=(-0.18, 0.0, 0.0))
    add_beveled_box(bm_br, (1.06, -0.220, 1.23), (0.042, 0.012, 0.08), bevel=0.002, segs=1, rot_xyz=(-0.18, 0.0, 0.0))

    # --- SHELF 3 (Z = 1.50): Left = angled tactical datapad display; Center = full ledger row; Right = ceramic flagons + books ---
    # Angled bronze stand holding illuminated Old Republic tactical datapad (Canon Aurebesh, <= 0.64!)
    add_beveled_box(bm_br, (-1.02, -0.02, 1.55), (0.28, 0.20, 0.03), bevel=0.004, segs=1)
    add_beveled_box(bm_st, (-1.02, -0.01, 1.69), (0.24, 0.036, 0.28), bevel=0.006, segs=1, rot_xyz=(-0.28, 0.0, 0.0))
    add_beveled_box(bm_em, (-1.02, -0.030, 1.69), (0.19, 0.008, 0.22), bevel=0.001, segs=1, rot_xyz=(-0.28, 0.0, 0.0))
    add_book_row(-0.78, 1.50, [
        (0.052, 0.24, 0.33, 0, 0.0), (0.048, 0.23, 0.31, 2, 0.0),
        (0.054, 0.24, 0.35, 1, 0.0),
    ])
    # Center Bay: dense curated row of varied ledgers
    add_book_row(-0.36, 1.50, [
        (0.052, 0.24, 0.35, 1, 0.0), (0.046, 0.23, 0.31, 0, 0.0),
        (0.058, 0.24, 0.36, 2, 0.0), (0.044, 0.22, 0.29, 1, 0.0),
        (0.052, 0.24, 0.34, 0, 0.0), (0.050, 0.23, 0.32, 2, 0.0),
        (0.048, 0.24, 0.34, 1, 0.0), (0.054, 0.23, 0.33, 0, 0.0),
        (0.048, 0.24, 0.30, 2, 0.0), (0.050, 0.23, 0.34, 1, -0.14),
    ])
    # Right Bay: tall bronze carafe + bottle + stacked datapads
    add_lathe(bm_br, [(0.05, 0.0), (0.075, 0.08), (0.068, 0.17), (0.032, 0.23), (0.042, 0.28), (0.036, 0.29)], segs=12, center=(0.72, -0.02, 1.522))
    add_lathe(bm_bt, [(r * 0.96, z * 0.96) for r, z in bot_prof], segs=12, center=(0.90, 0.02, 1.522))
    add_book_row(1.02, 1.50, [
        (0.050, 0.23, 0.32, 0, 0.0), (0.054, 0.24, 0.34, 2, 0.0), (0.046, 0.22, 0.30, 1, 0.0),
    ])

    # --- SHELF 4 (Z = 1.96): Top Shelf = stacked antique trade manifests, brass astrolabe armillary, scroll tubes ---
    add_beveled_box(bm_bs, (-1.02, -0.02, 2.015), (0.38, 0.25, 0.062), bevel=0.005, segs=1, rot_xyz=(0.0, 0.0, 0.04))
    add_beveled_box(bm_bo, (-1.00, -0.02, 2.075), (0.34, 0.24, 0.056), bevel=0.005, segs=1, rot_xyz=(0.0, 0.0, -0.05))
    add_beveled_box(bm_bc, (-1.03, -0.02, 2.130), (0.30, 0.22, 0.052), bevel=0.005, segs=1, rot_xyz=(0.0, 0.0, 0.08))
    # Brass ship-chronometer astrolabe armillary sphere in Center Bay!
    add_cylinder(bm_br, (0.0, -0.02, 2.002), 0.095, 0.070, 0.04, segs=12)
    add_cylinder(bm_br, (0.0, -0.02, 2.065), 0.018, 0.018, 0.09, segs=8)
    add_torus_ring(bm_br, (0.0, -0.02, 2.18), 0.115, 0.012, major_segs=16, minor_segs=6, rot_xyz=(math.pi * 0.5, 0.0, 0.0))
    add_torus_ring(bm_br, (0.0, -0.02, 2.18), 0.105, 0.010, major_segs=16, minor_segs=6, rot_xyz=(0.55, 0.45, 0.0))
    add_torus_ring(bm_br, (0.0, -0.02, 2.18), 0.095, 0.010, major_segs=16, minor_segs=6, rot_xyz=(-0.45, 0.80, 0.0))
    add_octa_prism(bm_st, (0.0, -0.02, 2.18), (0.055, 0.055), 0.055, chamfer=0.35, bevel=0.006)
    # Right Bay: upright archive volumes + rolled bronze-capped scroll tube
    add_book_row(0.58, 1.96, [
        (0.050, 0.24, 0.34, 1, 0.0), (0.054, 0.24, 0.36, 0, 0.0),
        (0.048, 0.23, 0.32, 2, 0.0), (0.052, 0.24, 0.35, 1, 0.0),
    ])
    add_cylinder(bm_bo, (1.08, -0.02, 2.025), 0.036, 0.036, 0.32, segs=10, rot_xyz=(0.0, math.pi * 0.5, 0.12))
    add_cylinder(bm_br, (0.93, -0.04, 2.025), 0.040, 0.040, 0.025, segs=10, rot_xyz=(0.0, math.pi * 0.5, 0.12))
    add_cylinder(bm_br, (1.23, 0.00, 2.025), 0.040, 0.040, 0.025, segs=10, rot_xyz=(0.0, math.pi * 0.5, 0.12))

    objs = [
        make_mesh_obj("DojoBookcase_CarcassWood", bm_wd, mats["wood"], smooth=False),
        make_mesh_obj("DojoBookcase_VaultSteel", bm_st, mats["steel"], smooth=False),
        make_mesh_obj("DojoBookcase_AntiqueBronze", bm_br, mats["bronze"], smooth=True),
        make_mesh_obj("DojoBookcase_LedgersCrimson", bm_bc, mats["book_crimson"], smooth=False),
        make_mesh_obj("DojoBookcase_LedgersSlate", bm_bs, mats["book_slate"], smooth=False),
        make_mesh_obj("DojoBookcase_LedgersOchre", bm_bo, mats["book_ochre"], smooth=False),
        make_mesh_obj("DojoBookcase_CantinaBottles", bm_bt, mats["bottle"], smooth=True),
        make_mesh_obj("DojoBookcase_DatapadEmissive", bm_em, mats["datapad_em"], smooth=False),
    ]
    return [o for o in objs if o is not None]


def main() -> None:
    argv = sys.argv[sys.argv.index("--") + 1 :] if "--" in sys.argv else []
    ap = argparse.ArgumentParser(description="Build 207tel Secret Sliding Bookcase Door GLB.")
    ap.add_argument("--pack-dir", type=Path, default=Path("pack"))
    args = ap.parse_args(argv)

    out_glb = args.pack_dir / "models" / "pr_tel_dojo_bookcase.glb"
    clear_scene()
    with tempfile.TemporaryDirectory(prefix="pr_tel_bookcase_") as td:
        mats = _build_materials(Path(td))
        objs = build_dojo_bookcase(mats)
        bmin, bmax = export_odyssey_glb(objs, out_glb, target_min_z=0.0)
        sx, sy, sz = bmax[0] - bmin[0], bmax[1] - bmin[1], bmax[2] - bmin[2]
        kb = out_glb.stat().st_size / 1024.0
        print(
            f"[build_telos_dojo_bookcase] wrote {out_glb.name} ({kb:.1f} KB) | "
            f"size=({sx:.2f}, {sy:.2f}, {sz:.2f}) | "
            f"min=({bmin[0]:+.2f},{bmin[1]:+.2f},{bmin[2]:+.2f}) "
            f"max=({bmax[0]:+.2f},{bmax[1]:+.2f},{bmax[2]:+.2f})"
        )


if __name__ == "__main__":
    main()
