#!/usr/bin/env python3
"""
Project Redemption — High-Craft 3951 BBY Star Wars Non-Character Environment GLB Builder
(Blender 4.5 + NumPy, 100% Clean-Room Procedural, `extras.odyssey_z_up = true`)

NOTE: Strictly owns ONLY `pack/models/pr_env_*.glb`.
Does NOT overwrite `pack/models/pr_nar_*.glb` (owned by `tools/assets/build_nar_shaddaa_assets.py`)
or `pack/textures/pr_*.png` (owned by `build_planetary_skies.py` & `build_nar_shaddaa_assets.py`).

Pack 1 (Core 6 Reworked + 4 Industrial Cargo Containers = 10 GLBs):
  1. pr_env_comp_pnl.glb      (plc_comppnl, plc_comppnl_b)    1.66 x 0.40 x 1.44 m, front -Y
  2. pr_env_crate.glb         (plc_crate)                     0.37 x 0.82 x 0.75 m
  3. pr_env_locker.glb        (plc_footlker)                  0.60 x 1.20 x 0.40 m, front -X
  4. pr_env_kolto.glb         (plc_kolp1, plc_kolp2)          1.06 x 1.00 x 2.22 m, front -Y
  5. pr_env_cantina_tbl.glb   (plc_mantab2)                   1.47 x 1.47 x 0.75 m, flush top
  6. pr_env_workbench.glb     (plc_reptab1, plc_reptab2)      2.12 x 0.96 x 1.64 m, front -Y
  7. pr_env_plasteel_cyl.glb  (plc_plstccrt)                  0.75 x 0.75 x 0.83 m
  8. pr_env_metal_crate.glb   (plc_metalbox)                  0.96 x 0.96 x 0.69 m
  9. pr_env_fuel_barrel.glb   (plc_barrel2, plc_barrel1)      1.25 x 1.49 x 1.42 m
 10. pr_env_metal_case.glb    (plc_bag02)                     0.45 x 0.42 x 0.09 m

Usage:
  blender -b --python tools/assets/build_env_overhaul_glb.py -- --pack-dir pack [--pack 1|2|3|all] [--only stem1,stem2]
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

# Allow direct import of sibling modules when run via `blender -b --python ...`
_ASSETS_DIR = str(Path(__file__).resolve().parent)
if _ASSETS_DIR not in sys.path:
    sys.path.insert(0, _ASSETS_DIR)

from build_env_pbr_lib import (  # noqa: E402
    StarWarsMaterialCache,
    _draw_seg,
    add_beveled_box,
    add_clasp_latch,
    add_curved_shell_arc,
    add_cylinder,
    add_hollow_box,
    add_hollow_octa,
    add_hollow_prism,
    add_lathe,
    add_louver_vent,
    add_octa_prism,
    add_quad_panel,
    add_swept_polyline,
    add_tapered_box,
    add_torus_ring,
    add_tube_between,
    brushed_noise,
    ensure_positive_uvs,
    fbm,
    height_to_normal,
    make_hinged_lid_obj,
    make_mesh_obj,
    make_pbr_mat,
    rect_pts_2d,
    render_aurebesh_text,
    run_prop_batch,
)


def _add_uv_quad_panel(
    bm: bmesh.types.BMesh,
    center: tuple[float, float, float],
    width: float,
    height: float,
    rot_xyz: tuple[float, float, float] = (0.0, 0.0, 0.0),
    uv_rect: tuple[float, float, float, float] = (0.0, 0.0, 1.0, 1.0),
) -> None:
    """Single quad facing -Y at rot_xyz=(0,0,0), strictly positive UV area in `uv_rect=(u0,v0,u1,v1)`."""
    uv_layer = bm.loops.layers.uv.verify()
    hw, hh = width * 0.5, height * 0.5
    u0, v0, u1, v1 = uv_rect
    m = Matrix.Translation(Vector(center)) @ Euler(rot_xyz, "XYZ").to_matrix().to_4x4()
    pts = [Vector((-hw, 0.0, -hh)), Vector((hw, 0.0, -hh)), Vector((hw, 0.0, hh)), Vector((-hw, 0.0, hh))]
    verts = [bm.verts.new(m @ p) for p in pts]
    face = bm.faces.new(verts)
    for loop, uv in zip(face.loops, [(u0, v0), (u1, v0), (u1, v1), (u0, v1)]):
        loop[uv_layer].uv = uv


def _make_uv_clean_obj(
    name: str,
    bm: bmesh.types.BMesh,
    mat: bpy.types.Material,
    smooth: bool = False,
    recalc: bool = True,
) -> bpy.types.Object:
    """Triangulates and enforces strictly positive UV winding (0% inverted UV tris in meshscope)."""
    if recalc and len(bm.faces) > 2:
        bmesh.ops.recalc_face_normals(bm, faces=bm.faces)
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


def _make_comp_3screen_materials(tmp_dir: Path) -> dict[str, bpy.types.Material]:
    """
    Clean newly-installed Citadel/Republic brushed hardware + 1536x512 3-panel procedural
    Star Wars 3951 BBY emissive UI atlas (bloom-safe emissive):
      - Left   (U in [0.000, 0.333]): Aurebesh corporate ledger / Restoration Zone manifest (amber+cyan)
      - Center (U in [0.333, 0.667]): Wireframe orbital tactical Telos IV + Citadel Station schematic
      - Right  (U in [0.667, 1.000]): Subspace frequency spectrum, power-conduit bus & security bar graphs
    """
    mats: dict[str, bpy.types.Material] = {}

    # --- Clean Newly-Installed Citadel Hardware PBR Finishes ---
    def _clean_metal(mname: str, rgb: tuple[float, float, float], seed: int, metal: float, rough: float) -> bpy.types.Material:
        S = 512
        yy, xx = np.mgrid[0:S, 0:S].astype(np.float32) / S
        br = brushed_noise(S, S, seed, horiz=True)
        n_f = fbm(S, S, seed + 13, 4)
        seam_x = ((np.abs((xx * 2.0) % 1.0 - 0.5) > 0.491) | (np.abs(xx - 0.5) < 0.004)).astype(np.float32)
        seam_y = ((np.abs((yy * 2.0) % 1.0 - 0.5) > 0.491) | (np.abs(yy - 0.25) < 0.003) | (np.abs(yy - 0.75) < 0.003)).astype(np.float32)
        seams = np.maximum(seam_x, seam_y)
        lx, ly = (xx * 2.0) % 1.0, (yy * 2.0) % 1.0
        rivets = np.zeros((S, S), dtype=np.float32)
        for rx in (0.045, 0.955):
            for ry in (0.045, 0.955):
                rivets = np.maximum(rivets, np.clip(1.0 - np.hypot(lx - rx, ly - ry) / 0.014, 0.0, 1.0))
        h = np.clip(0.55 + 0.09 * br + 0.04 * n_f - 0.40 * seams + 0.18 * rivets, 0.0, 1.0)
        mod = 0.90 + 0.14 * br + 0.05 * n_f - 0.22 * seams - 0.06 * rivets
        albedo = np.clip(np.stack([rgb[0] * mod, rgb[1] * mod, rgb[2] * mod], axis=-1), 0.02, 0.90).astype(np.float32)
        orm = np.stack([
            np.clip(0.98 - 0.42 * seams - 0.12 * rivets, 0.42, 1.0),
            np.clip(rough + 0.12 * (1.0 - br) + 0.18 * seams, 0.14, 0.78),
            np.clip(metal - 0.20 * seams, 0.20, 0.96),
        ], axis=-1).astype(np.float32)
        return make_pbr_mat(mname, tmp_dir, albedo, normal=height_to_normal(h, 2.2), orm=orm)

    mats["steel"] = _clean_metal("pr_sw_comp_citadel_steel", (0.50, 0.54, 0.58), 6101, 0.80, 0.28)
    mats["dark"] = _clean_metal("pr_sw_comp_citadel_dark", (0.17, 0.19, 0.23), 6102, 0.74, 0.34)
    mats["brass"] = _clean_metal("pr_sw_comp_citadel_brass", (0.72, 0.58, 0.30), 6103, 0.88, 0.24)

    # --- 1024x1024 POT 2x2 3-Screen Star Wars 3951 BBY Emissive UI Atlas ---
    # Quadrants (row 0 = top PNG = Blender V in [0.5..1.0], row 512 = bottom PNG = Blender V in [0.0..0.5]):
    #   Top-Left     [0:512,   0:512]   -> Panel 1 (Left wing: Aurebesh Corporate Ledger)
    #   Top-Right    [0:512,   512:1024]-> Panel 2 (Center: Telos IV Orbital Tactical Projection)
    #   Bottom-Left  [512:1024,0:512]   -> Panel 3 (Right wing: Subspace Frequency / Power / Bars)
    H, TW = 512, 512
    atlas = np.zeros((H * 2, TW * 2, 3), dtype=np.float32)
    yy, xx = np.mgrid[0:H, 0:TW].astype(np.float32)
    u = xx / TW
    v = 1.0 - (yy / H)  # v=0 bottom, v=1 top (upright!)
    scan = 0.90 + 0.10 * np.sin(v * 110.0 * math.tau)
    vig = np.clip(1.0 - 0.45 * ((u - 0.5) ** 2 + (v - 0.5) ** 2), 0.62, 1.0)
    border = (
        (((np.abs(u - 0.03) < 0.008) | (np.abs(u - 0.97) < 0.008)) & (v > 0.035) & (v < 0.965))
        | (((np.abs(v - 0.035) < 0.009) | (np.abs(v - 0.965) < 0.009)) & (u > 0.03) & (u < 0.97))
    ).astype(np.float32)
    # Corner calibration L-ticks
    corners = (
        (((u < 0.11) | (u > 0.89)) & ((np.abs(v - 0.035) < 0.015) | (np.abs(v - 0.965) < 0.015)))
        | (((v < 0.12) | (v > 0.88)) & ((np.abs(u - 0.03) < 0.014) | (np.abs(u - 0.97) < 0.014)))
    ).astype(np.float32)

    # ===== PANEL 1 (LEFT): Aurebesh Corporate Ledger / Restoration Zone Manifest (Amber + Cyan) =====
    p1_r = np.full((H, TW), 0.045, dtype=np.float32)
    p1_g = np.full((H, TW), 0.038, dtype=np.float32)
    p1_b = np.full((H, TW), 0.025, dtype=np.float32)
    hdr1 = ((v > 0.82) & (v < 0.93) & (u > 0.05) & (u < 0.95)).astype(np.float32)
    t_hdr1 = render_aurebesh_text(H, TW, "CZERKA LEDGER", 0.07, 0.78, 0.835, 0.915, stroke=0.0075)
    # Column rules & horizontal row rules
    col_rule = ((np.abs(u - 0.14) < 0.004) | (np.abs(u - 0.62) < 0.004)) & (v > 0.16) & (v < 0.80)
    row_rules = np.zeros((H, TW), dtype=np.float32)
    amber_pills = np.zeros((H, TW), dtype=np.float32)
    cyan_pills = np.zeros((H, TW), dtype=np.float32)
    data_bars = np.zeros((H, TW), dtype=np.float32)
    ledger_txt = np.zeros((H, TW), dtype=np.float32)
    rows_spec = [
        ("RESTORE ZN", 0.70, True,  0.84),
        ("ORE QUOTA",  0.58, False, 0.62),
        ("CRED LOG",   0.46, True,  0.92),
        ("FUEL CELL",  0.34, False, 0.48),
        ("SHIP MAN",   0.22, True,  0.76),
    ]
    for label, ry, is_amb, fill_w in rows_spec:
        row_rules = np.maximum(row_rules, ((np.abs(v - (ry - 0.03)) < 0.003) & (u > 0.055) & (u < 0.945)).astype(np.float32))
        pill = ((u > 0.065) & (u < 0.12) & (v > ry + 0.005) & (v < ry + 0.065)).astype(np.float32)
        if is_amb:
            amber_pills = np.maximum(amber_pills, pill)
        else:
            cyan_pills = np.maximum(cyan_pills, pill)
        ledger_txt = np.maximum(ledger_txt, render_aurebesh_text(H, TW, label, 0.16, 0.59, ry, ry + 0.072, stroke=0.0062))
        bx1 = 0.65 + fill_w * 0.27
        bar = ((u > 0.65) & (u < bx1) & (v > ry + 0.015) & (v < ry + 0.055)).astype(np.float32)
        bar_segs = (((u * 40.0) % 1.0) < 0.74).astype(np.float32)
        data_bars = np.maximum(data_bars, bar * bar_segs)
    # Footer checksum strip
    ftr1 = ((v > 0.06) & (v < 0.13) & (u > 0.055) & (u < 0.945)).astype(np.float32)
    t_ftr1 = render_aurebesh_text(H, TW, "SECTOR 082 OK", 0.08, 0.76, 0.07, 0.12, stroke=0.0055)
    p1 = np.stack([
        p1_r + 0.58 * border + 0.72 * corners + 0.74 * hdr1 * (1.0 - 0.82 * t_hdr1) + 0.78 * amber_pills + 0.16 * cyan_pills + 0.74 * ledger_txt + 0.68 * data_bars + 0.16 * ftr1 + 0.65 * t_ftr1 + 0.24 * col_rule + 0.18 * row_rules,
        p1_g + 0.40 * border + 0.52 * corners + 0.48 * hdr1 * (1.0 - 0.82 * t_hdr1) + 0.50 * amber_pills + 0.68 * cyan_pills + 0.58 * ledger_txt + 0.46 * data_bars + 0.12 * ftr1 + 0.52 * t_ftr1 + 0.18 * col_rule + 0.14 * row_rules,
        p1_b + 0.12 * border + 0.16 * corners + 0.10 * hdr1 * (1.0 - 0.82 * t_hdr1) + 0.10 * amber_pills + 0.74 * cyan_pills + 0.22 * ledger_txt + 0.14 * data_bars + 0.10 * ftr1 + 0.18 * t_ftr1 + 0.10 * col_rule + 0.08 * row_rules,
    ], axis=-1) * (scan * vig)[:, :, None]
    atlas[0:H, 0:TW, :] = np.clip(p1, 0.0, 0.86)

    # ===== PANEL 2 (CENTER): Wireframe Orbital Tactical Projection of Telos IV & Citadel Station =====
    p2_r = np.full((H, TW), 0.018, dtype=np.float32)
    p2_g = np.full((H, TW), 0.065, dtype=np.float32)
    p2_b = np.full((H, TW), 0.135, dtype=np.float32)
    # Fine tactical polar & cartesian grid
    grid2 = (
        ((np.abs((u * 12.0) % 1.0 - 0.5) > 0.475) | (np.abs((v * 12.0) % 1.0 - 0.5) > 0.475))
        & (u > 0.05) & (u < 0.95) & (v > 0.13) & (v < 0.84)
    ).astype(np.float32) * 0.14
    hdr2 = ((v > 0.85) & (v < 0.94) & (u > 0.05) & (u < 0.95)).astype(np.float32)
    t_hdr2 = render_aurebesh_text(H, TW, "TELOS IV ORBIT", 0.11, 0.89, 0.862, 0.93, stroke=0.0068)
    t_ftr2 = render_aurebesh_text(H, TW, "CITADEL GRID", 0.20, 0.80, 0.055, 0.115, stroke=0.0060)

    # Planet Telos IV 3D wireframe sphere centered at (0.50, 0.49), radius R=0.23, tilted 18 deg!
    cx, cy, R = 0.50, 0.49, 0.225
    ang_t = math.radians(18.0)
    du, dv = u - cx, v - cy
    tu = du * math.cos(ang_t) + dv * math.sin(ang_t)
    tv = -du * math.sin(ang_t) + dv * math.cos(ang_t)
    dist = np.hypot(du, dv)
    in_sphere = dist <= R
    # Sphere limb & soft atmospheric glow
    limb = np.exp(-((dist - R) / 0.0065) ** 2)
    atmo = np.clip(1.0 - np.abs(dist - R) / 0.045, 0.0, 1.0) * 0.22
    # Wireframe latitude circles & meridian ellipses inside tilted sphere
    wire = np.zeros((H, TW), dtype=np.float32)
    for lat_f in (-0.72, -0.42, -0.14, 0.14, 0.42, 0.72):
        wire = np.maximum(wire, np.exp(-((tv - lat_f * R) / 0.0045) ** 2) * in_sphere)
    # Meridians: x_proj = sqrt(R^2 - tv^2) * sin(lon)
    r_slice = np.sqrt(np.maximum(R * R - tv * tv, 1e-6))
    for lon_deg in (-65, -35, 0, 35, 65):
        s_lon = math.sin(math.radians(lon_deg))
        wire = np.maximum(wire, np.exp(-((tu - r_slice * s_lon) / 0.0045) ** 2) * in_sphere)
    # Soft emerald-cyan restoration zone patch on Telos northern hemisphere
    rest_patch = (in_sphere & (tv > 0.04) & (tv < 0.15) & (tu > -0.11) & (tu < 0.08)).astype(np.float32) * 0.28

    # Tilted elliptical Citadel Station orbital ring around Telos IV!
    ring_ang = math.radians(-22.0)
    ru = du * math.cos(ring_ang) + dv * math.sin(ring_ang)
    rv = -du * math.sin(ring_ang) + dv * math.cos(ring_ang)
    ell = np.hypot(ru / 0.365, rv / 0.125)
    # Front arc passes over planet; back arc occluded behind planet!
    front_arc = (rv <= 0.0) | (~in_sphere)
    orbit_ring = np.exp(-((ell - 1.0) / 0.022) ** 2) * front_arc
    # Outer tactical targeting ring & 4 cardinal tick marks
    targ_ring = np.exp(-((dist - 0.315) / 0.0045) ** 2) * (((np.arctan2(dv, du) * 8.0 / math.pi) % 1.0) < 0.65)
    cross = (
        ((np.abs(du) < 0.003) & (np.abs(dv) > 0.26) & (np.abs(dv) < 0.35))
        | ((np.abs(dv) < 0.003) & (np.abs(du) > 0.26) & (np.abs(du) < 0.35))
    ).astype(np.float32)
    # 6 Citadel Station orbital module beacon nodes along the orbital ellipse (amber highlights!)
    beacons = np.zeros((H, TW), dtype=np.float32)
    for k in range(6):
        ba = k * (math.tau / 6.0) + 0.35
        bx_r, by_r = 0.365 * math.cos(ba), 0.125 * math.sin(ba)
        if by_r > 0.0 and math.hypot(bx_r, by_r) < R:
            continue
        bx = cx + bx_r * math.cos(-ring_ang) + by_r * math.sin(-ring_ang)
        by = cy - bx_r * math.sin(-ring_ang) + by_r * math.cos(-ring_ang)
        beacons = np.maximum(beacons, np.exp(-((u - bx) ** 2 + (v - by) ** 2) / (0.013 ** 2)))
    # Side vertical telemetry scale ticks on far left & right flanks
    side_bars = (
        (((u > 0.065) & (u < 0.105)) | ((u > 0.895) & (u < 0.935)))
        & (v > 0.22) & (v < 0.76)
        & (((v * 26.0) % 1.0) < 0.45)
    ).astype(np.float32) * 0.65

    cy_sig = np.clip(border * 0.7 + corners * 0.85 + limb + wire * 0.78 + targ_ring * 0.65 + cross * 0.75 + side_bars + t_ftr2 * 0.85, 0.0, 1.0)
    p2 = np.stack([
        p2_r + grid2 * 0.15 + 0.12 * hdr2 * (1.0 - 0.80 * t_hdr2) + 0.18 * cy_sig + 0.78 * beacons + 0.58 * orbit_ring + 0.08 * atmo + 0.08 * rest_patch,
        p2_g + grid2 * 0.55 + 0.58 * hdr2 * (1.0 - 0.80 * t_hdr2) + 0.72 * cy_sig + 0.56 * beacons + 0.72 * orbit_ring + 0.48 * atmo + 0.55 * rest_patch,
        p2_b + grid2 * 0.80 + 0.74 * hdr2 * (1.0 - 0.80 * t_hdr2) + 0.82 * cy_sig + 0.14 * beacons + 0.68 * orbit_ring + 0.68 * atmo + 0.34 * rest_patch,
    ], axis=-1) * (scan * vig)[:, :, None]
    atlas[0:H, TW : 2 * TW, :] = np.clip(p2, 0.0, 0.86)

    # ===== PANEL 3 (RIGHT): Subspace Frequency Spectrum, Power-Conduit Schematic & Security Bar Graphs =====
    p3_r = np.full((H, TW), 0.018, dtype=np.float32)
    p3_g = np.full((H, TW), 0.070, dtype=np.float32)
    p3_b = np.full((H, TW), 0.085, dtype=np.float32)
    hdr3 = ((v > 0.82) & (v < 0.93) & (u > 0.05) & (u < 0.95)).astype(np.float32)
    t_hdr3 = render_aurebesh_text(H, TW, "SUBSPACE PWR", 0.08, 0.88, 0.835, 0.915, stroke=0.0072)
    # Section divider lines at v=0.58 and v=0.36
    div3 = (((np.abs(v - 0.58) < 0.004) | (np.abs(v - 0.35) < 0.004)) & (u > 0.05) & (u < 0.95)).astype(np.float32)

    # Upper zone (v=0.60..0.79): Subspace oscilloscope frequency spectrum (cyan carrier + amber harmonic)
    in_osc = (u > 0.06) & (u < 0.94) & (v > 0.59) & (v < 0.80)
    osc_grid = in_osc & ((np.abs((u * 14.0) % 1.0 - 0.5) > 0.47) | (np.abs((v * 20.0) % 1.0 - 0.5) > 0.46))
    wy1 = 0.695 + 0.068 * np.sin(u * 22.0) * np.exp(-((u - 0.50) * 2.1) ** 2) + 0.022 * np.sin(u * 64.0)
    wy2 = 0.695 + 0.044 * np.cos(u * 34.0 + 0.8) * np.exp(-((u - 0.48) * 1.9) ** 2)
    wave_cy = np.exp(-((v - wy1) / 0.0085) ** 2) * in_osc
    wave_am = np.exp(-((v - wy2) / 0.0065) ** 2) * in_osc * 0.85

    # Middle zone (v=0.37..0.56): Power-conduit bus schematic with glowing relay nodes!
    conduit = np.zeros((H, TW), dtype=np.float32)
    for (ax, ay), (bx, by) in [
        ((0.09, 0.52), (0.38, 0.52)), ((0.38, 0.52), (0.48, 0.46)), ((0.48, 0.46), (0.91, 0.46)),
        ((0.09, 0.41), (0.58, 0.41)), ((0.58, 0.41), (0.68, 0.46)),
        ((0.28, 0.52), (0.28, 0.41)), ((0.76, 0.53), (0.76, 0.40)), ((0.64, 0.53), (0.91, 0.53)),
    ]:
        _draw_seg(conduit, u, v, (ax, ay), (bx, by), half_w=0.0065)
    nodes_cy = np.zeros((H, TW), dtype=np.float32)
    nodes_am = np.zeros((H, TW), dtype=np.float32)
    for nx, ny, is_a in [(0.14, 0.52, False), (0.28, 0.465, True), (0.48, 0.46, False), (0.68, 0.46, True), (0.76, 0.53, False), (0.86, 0.46, False)]:
        blob = np.exp(-((u - nx) ** 2 + (v - ny) ** 2) / (0.017 ** 2))
        if is_a:
            nodes_am = np.maximum(nodes_am, blob)
        else:
            nodes_cy = np.maximum(nodes_cy, blob)

    # Lower zone (v=0.06..0.33): 12-column security sector bar graph equalizer!
    bar_vals = [0.62, 0.84, 0.52, 0.94, 0.76, 0.46, 0.88, 0.68, 0.92, 0.56, 0.78, 0.42]
    bars_em = np.zeros((H, TW), dtype=np.float32)
    bars_pk = np.zeros((H, TW), dtype=np.float32)
    for bi, bh in enumerate(bar_vals):
        bx0 = 0.075 + bi * 0.072
        bx1 = bx0 + 0.050
        top_v = 0.07 + bh * 0.23
        seg_mask = (((v * 48.0) % 1.0) < 0.72).astype(np.float32)
        m_bar = ((u > bx0) & (u < bx1) & (v > 0.07) & (v < top_v - 0.022)).astype(np.float32) * seg_mask
        m_pk = ((u > bx0) & (u < bx1) & (v >= top_v - 0.022) & (v < top_v)).astype(np.float32)
        bars_em = np.maximum(bars_em, m_bar)
        bars_pk = np.maximum(bars_pk, m_pk)

    p3 = np.stack([
        p3_r + 0.14 * border + 0.22 * corners + 0.12 * hdr3 * (1.0 - 0.82 * t_hdr3) + 0.16 * wave_cy + 0.80 * wave_am + 0.20 * conduit + 0.16 * nodes_cy + 0.82 * nodes_am + 0.16 * bars_em + 0.82 * bars_pk + 0.12 * div3,
        p3_g + 0.62 * border + 0.72 * corners + 0.68 * hdr3 * (1.0 - 0.82 * t_hdr3) + 0.78 * wave_cy + 0.54 * wave_am + 0.68 * conduit + 0.78 * nodes_cy + 0.54 * nodes_am + 0.74 * bars_em + 0.54 * bars_pk + 0.42 * div3 + 0.12 * osc_grid,
        p3_b + 0.56 * border + 0.68 * corners + 0.58 * hdr3 * (1.0 - 0.82 * t_hdr3) + 0.80 * wave_cy + 0.12 * wave_am + 0.52 * conduit + 0.72 * nodes_cy + 0.12 * nodes_am + 0.56 * bars_em + 0.12 * bars_pk + 0.42 * div3 + 0.16 * osc_grid,
    ], axis=-1) * (scan * vig)[:, :, None]
    atlas[H : 2 * H, 0:TW, :] = np.clip(p3, 0.0, 0.86)

    emissive = np.clip(atlas * 0.88, 0.0, 0.82).astype(np.float32)
    mats["screens"] = make_pbr_mat(
        "pr_sw_comp_3screen_atlas",
        tmp_dir,
        atlas,
        emissive=emissive,
        emissive_strength=0.72,
        metallic=0.06,
        roughness=0.14,
        double_sided=False,
        extras={"pulse_hz": 0.35, "emissive_boost": 1.0},
    )
    return mats


# ---------------------------------------------------------------------------
# 1. pr_env_comp_pnl.glb — Old Republic 3-Screen Tactical Computer Console
#    Vanilla plc_comppnl: X=[-0.84,0.85], Y=[-0.02,0.38], Z=[0,1.44], front -Y
#    3 UNMISTAKABLY DISTINCT Star Wars 3951 BBY UI screens on a 1536x512 atlas,
#    newly-installed Citadel Station brushed titanium finish, 0% inverted UVs!
# ---------------------------------------------------------------------------

def build_env_comp_pnl(c: StarWarsMaterialCache) -> list[bpy.types.Object]:
    cm = _make_comp_3screen_materials(c.tmp_dir)
    bm_ds, bm_dk, bm_br, bm_rb = bmesh.new(), bmesh.new(), bmesh.new(), bmesh.new()
    bm_scr, bm_cy, bm_am = bmesh.new(), bmesh.new(), bmesh.new()

    # Weighted octagonal floor anchor plinth & tapered central Republic column (Z=0.0..0.98)
    add_octa_prism(bm_dk, (0.0, 0.19, 0.045), (0.50, 0.36), 0.09, chamfer=0.26, bevel=0.012)
    add_beveled_box(bm_rb, (0.0, 0.19, 0.015), (0.52, 0.38, 0.03), bevel=0.005, segs=1)
    add_tapered_box(bm_ds, (0.0, 0.21, 0.50), (0.38, 0.30), (0.32, 0.26), 0.86, bevel=0.016)
    # Column structural side ribs & recessed service vent louvers facing -Y
    for sx in (-0.175, 0.175):
        add_beveled_box(bm_dk, (sx, 0.20, 0.50), (0.045, 0.24, 0.82), bevel=0.008)
    add_louver_vent(bm_dk, bm_ds, (0.0, 0.068, 0.42), 0.22, 0.34, depth=0.022, n_slats=6)
    add_beveled_box(bm_br, (0.0, 0.072, 0.72), (0.18, 0.022, 0.045), bevel=0.004)
    # Rear conduit pipes running cleanly down column spine
    for cx in (-0.09, 0.0, 0.09):
        add_cylinder(bm_dk, (cx, 0.355, 0.52), 0.024, 0.024, 0.88, segs=12)

    # Sweeping Old Republic T-wing upper console deck (X=[-0.83,0.83], Z=0.92..1.44)
    # Center hooded tactical monitor bay angled back ~13 deg so screen faces -Y/+Z
    tilt = -0.22
    add_beveled_box(bm_dk, (0.0, 0.20, 1.18), (0.74, 0.28, 0.46), bevel=0.022, rot_xyz=(tilt, 0.0, 0.0))
    # Protective overhanging top & side glare hood shrouding the main screen
    add_beveled_box(bm_ds, (0.0, 0.13, 1.405), (0.78, 0.32, 0.055), bevel=0.012, rot_xyz=(tilt, 0.0, 0.0))
    for sx in (-0.365, 0.365):
        add_beveled_box(bm_ds, (sx, 0.145, 1.19), (0.05, 0.30, 0.44), bevel=0.010, rot_xyz=(tilt, 0.0, 0.0))
    # CENTER SCREEN (Panel 2: Wireframe Telos IV Orbital Tactical Projection -> Top-Right quadrant!)
    _add_uv_quad_panel(
        bm_scr, (0.0, 0.056, 1.198), 0.62, 0.34,
        rot_xyz=(tilt, 0.0, 0.0), uv_rect=(0.504, 0.504, 0.996, 0.996),
    )

    # Sweeping tapered lateral telemetry wings -- Left = Ledger/Manifest (Top-Left), Right = Subspace/Power/Bars (Bottom-Left)!
    wing_uvs = {
        -1.0: (0.004, 0.504, 0.496, 0.996),   # Left wing: Aurebesh Ledger
        +1.0: (0.004, 0.004, 0.496, 0.496),   # Right wing: Subspace + Power + Bars
    }
    for sign in (-1.0, 1.0):
        add_tapered_box(
            bm_ds, (sign * 0.59, 0.22, 1.19),
            (0.46, 0.24), (0.42, 0.20), 0.32,
            bevel=0.016, rot_xyz=(tilt, 0.0, -sign * 0.10),
        )
        add_beveled_box(
            bm_dk, (sign * 0.57, 0.125, 1.21),
            (0.36, 0.05, 0.24), bevel=0.008, rot_xyz=(tilt, 0.0, -sign * 0.10),
        )
        _add_uv_quad_panel(
            bm_scr, (sign * 0.568, 0.095, 1.215),
            0.29, 0.18, rot_xyz=(tilt, 0.0, -sign * 0.10), uv_rect=wing_uvs[sign],
        )
        add_beveled_box(
            bm_dk, (sign * 0.81, 0.24, 1.19),
            (0.045, 0.20, 0.26), bevel=0.008, rot_xyz=(tilt, 0.0, -sign * 0.10),
        )
        add_beveled_box(
            bm_br, (sign * 0.40, 0.18, 0.98),
            (0.14, 0.18, 0.05), bevel=0.006,
        )

    # Sloped physical keypad / data-input ledge protruding cleanly to Y=-0.02
    add_beveled_box(bm_dk, (0.0, 0.065, 0.935), (0.76, 0.17, 0.055), bevel=0.010, rot_xyz=(-0.48, 0.0, 0.0))
    add_beveled_box(bm_rb, (0.0, 0.035, 0.955), (0.64, 0.11, 0.016), bevel=0.003, segs=1, rot_xyz=(-0.48, 0.0, 0.0))
    for row_i, (ky, kz) in enumerate([(0.055, 0.975), (0.015, 0.955)]):
        for col_i in range(-4, 5):
            kx = col_i * 0.068
            target_bm = bm_cy if (row_i == 0 and col_i in (-3, -2, 2)) else (bm_am if (row_i == 0 and col_i == 3) else bm_ds)
            add_beveled_box(target_bm, (kx, ky, kz), (0.046, 0.024, 0.016), bevel=0.003, segs=1, rot_xyz=(-0.48, 0.0, 0.0))
    for lx, lbm in [(-0.26, bm_cy), (-0.21, bm_cy), (-0.16, bm_am), (0.21, bm_cy), (0.26, bm_am)]:
        add_beveled_box(lbm, (lx, 0.01, 1.39), (0.032, 0.018, 0.014), bevel=0.002, segs=1, rot_xyz=(tilt, 0.0, 0.0))

    return [
        _make_uv_clean_obj("comp_ds", bm_ds, cm["steel"]),
        _make_uv_clean_obj("comp_dk", bm_dk, cm["dark"]),
        _make_uv_clean_obj("comp_br", bm_br, cm["brass"]),
        _make_uv_clean_obj("comp_rb", bm_rb, c.get("rubber_trim")),
        _make_uv_clean_obj("comp_scr", bm_scr, cm["screens"], recalc=False),
        _make_uv_clean_obj("comp_cy", bm_cy, c.get("led_cyan")),
        _make_uv_clean_obj("comp_am", bm_am, c.get("led_amber")),
    ]


# ---------------------------------------------------------------------------
# 2. pr_env_crate.glb — Corellian / Republic Tapered Cargo Case (Hinged pr_lid!)
#    Vanilla plc_crate: X=[-0.19,0.19] (0.37), Y=[-0.41,0.41] (0.83), Z=[0,0.75]
# ---------------------------------------------------------------------------

def build_env_crate(c: StarWarsMaterialCache) -> list[bpy.types.Object]:
    bm_ol, bm_ds, bm_dk, bm_br, bm_rb, bm_am = (
        bmesh.new(), bmesh.new(), bmesh.new(), bmesh.new(), bmesh.new(), bmesh.new()
    )
    lid_ol, lid_ds, lid_dk, lid_br = bmesh.new(), bmesh.new(), bmesh.new(), bmesh.new()

    # === BODY (Hollow Lower Cargo Tub + Recessed Armored Interior Cavity) ===
    for sy in (-0.30, 0.0, 0.30):
        add_beveled_box(bm_rb, (0.0, sy, 0.022), (0.36, 0.09, 0.044), bevel=0.006, segs=1)
    # Hollow lower reinforced olive hull (Z=0.04..0.442) with dark recessed interior liner
    add_hollow_box(
        bm_ol, bm_dk, (0.0, 0.0, 0.241), (0.35, 0.78, 0.402),
        wall=0.036, floor_thick=0.055, bevel=0.012, uv_scale=1.1,
    )
    # Lower rim shock bumper collar (open-center frame so tub interior is wide open!) & corner guards
    add_hollow_box(
        bm_dk, None, (0.0, 0.0, 0.430), (0.374, 0.808, 0.028),
        wall=0.046, bevel=0.006, open_bottom=True,
    )
    for sx in (-0.165, 0.165):
        for sy in (-0.378, 0.378):
            add_beveled_box(bm_rb, (sx, sy, 0.236), (0.046, 0.052, 0.39), bevel=0.008, segs=1)
    # Molded side stiffening ribs + front (-X) lower clasps & status pip
    for sx_s in (-1.0, 1.0):
        for ly in (-0.23, 0.23):
            add_beveled_box(bm_ds, (sx_s * 0.178, ly, 0.22), (0.016, 0.055, 0.26), bevel=0.004)
    for ly in (-0.23, 0.23):
        # Front (-X) lower latch plates on body
        add_beveled_box(bm_dk, (-0.184, ly, 0.402), (0.022, 0.072, 0.076), bevel=0.004, segs=1)
        add_beveled_box(bm_br, (-0.194, ly, 0.402), (0.014, 0.038, 0.054), bevel=0.003, segs=1)
        # Rear (+X) forged barrel hinge brackets & brass pivot pins along hinge axis X=+0.188, Z=0.446
        add_beveled_box(bm_dk, (0.182, ly, 0.414), (0.026, 0.088, 0.056), bevel=0.004, segs=1)
        add_cylinder(bm_br, (0.188, ly, 0.446), 0.012, 0.012, 0.094, segs=12, rot_xyz=(math.pi * 0.5, 0.0, 0.0))
    add_beveled_box(bm_am, (-0.182, 0.0, 0.406), (0.012, 0.06, 0.016), bevel=0.002, segs=1)
    # Recessed forged end carry handles on -Y and +Y
    for sy_s in (-1.0, 1.0):
        add_beveled_box(bm_dk, (0.0, sy_s * 0.392, 0.30), (0.18, 0.025, 0.07), bevel=0.005)
        add_cylinder(bm_br, (0.0, sy_s * 0.406, 0.30), 0.012, 0.012, 0.14, segs=10, rot_xyz=(0.0, math.pi * 0.5, 0.0))

    # === ANIMATED LID (`pr_lid`, hinged at long rear +X spine X=+0.188, Z=0.446, swings +95 deg around +Y) ===
    # Hollow tapered upper olive clamshell lid (rotated Rx(pi) so open cavity faces -Z into the tub!)
    # Inner cavity (0.21 x 0.56) stays strictly inside the tapered 0.26 x 0.64 top cap (0 backface poke-through).
    add_hollow_prism(
        lid_ol, lid_dk, (0.0, 0.0, 0.573),
        rect_pts_2d(0.26, 0.64), rect_pts_2d(0.35, 0.78), rect_pts_2d(0.21, 0.56),
        height=0.254, floor_thick=0.042, bevel=0.010, rot_xyz=(math.pi, 0.0, 0.0), uv_scale=1.1,
    )
    # Upper rim lip collar on lid (open-center frame so lid cavity stays wide open!)
    add_hollow_box(
        lid_dk, None, (0.0, 0.0, 0.458), (0.372, 0.806, 0.024),
        wall=0.046, bevel=0.005, rot_xyz=(math.pi, 0.0, 0.0), open_bottom=True,
    )
    # Raised interlocking top stacking collar + recessed tie-bar (Z=0.70..0.75)
    add_beveled_box(lid_ds, (0.0, 0.0, 0.72), (0.25, 0.60, 0.055), bevel=0.010)
    add_beveled_box(lid_dk, (0.0, 0.0, 0.742), (0.16, 0.44, 0.018), bevel=0.004)
    # Front (-X) upper clasp catches & rear (+X) moving hinge knuckles
    for ly in (-0.23, 0.23):
        add_beveled_box(lid_dk, (-0.182, ly, 0.476), (0.022, 0.072, 0.052), bevel=0.004, segs=1)
        add_beveled_box(lid_br, (-0.192, ly, 0.474), (0.014, 0.042, 0.042), bevel=0.003, segs=1)
        add_beveled_box(lid_dk, (0.182, ly, 0.474), (0.028, 0.056, 0.052), bevel=0.004, segs=1)

    lid_obj = make_hinged_lid_obj(
        "pr_lid",
        [
            (lid_ol, c.get("republic_olive"), False),
            (lid_ds, c.get("durasteel"), False),
            (lid_dk, c.get("dark_chassis"), False),
            (lid_br, c.get("aged_brass"), False),
        ],
        pivot=(0.188, 0.0, 0.446),
        hinge_axis=(0.0, 1.0, 0.0),
        open_deg=95.0,
    )

    return [
        make_mesh_obj("crate_ol", bm_ol, c.get("republic_olive")),
        make_mesh_obj("crate_ds", bm_ds, c.get("durasteel")),
        make_mesh_obj("crate_dk", bm_dk, c.get("dark_chassis")),
        make_mesh_obj("crate_br", bm_br, c.get("aged_brass")),
        make_mesh_obj("crate_rb", bm_rb, c.get("rubber_trim")),
        make_mesh_obj("crate_am", bm_am, c.get("led_amber")),
        lid_obj,
    ]


# ---------------------------------------------------------------------------
# 3. pr_env_locker.glb — Old Republic Armored Military Footlocker (Hinged pr_lid!)
#    Vanilla plc_footlker: X=[-0.30,0.30], Y=[-0.60,0.60], Z=[0,0.40], front -X
# ---------------------------------------------------------------------------

def build_env_locker(c: StarWarsMaterialCache) -> list[bpy.types.Object]:
    bm_ol, bm_ds, bm_dk, bm_br, bm_rb, bm_cy, bm_am = (
        bmesh.new(), bmesh.new(), bmesh.new(), bmesh.new(), bmesh.new(), bmesh.new(), bmesh.new()
    )
    lid_ds, lid_dk, lid_br, lid_rb = bmesh.new(), bmesh.new(), bmesh.new(), bmesh.new()

    # === BODY (Hollow Armored Military Footlocker Tub + Interior Gear Tray Divider) ===
    for sy in (-0.42, 0.0, 0.42):
        add_beveled_box(bm_rb, (0.0, sy, 0.016), (0.56, 0.11, 0.032), bevel=0.005, segs=1)
    add_hollow_box(
        bm_ol, bm_dk, (0.0, 0.0, 0.160), (0.56, 1.15, 0.270),
        wall=0.042, floor_thick=0.052, bevel=0.012, uv_scale=0.9,
    )
    # Interior central divider bulkhead inside hollow trunk (visible when opened!)
    add_beveled_box(bm_dk, (0.0, 0.0, 0.155), (0.46, 0.028, 0.155), bevel=0.004, segs=1)
    # Lower rubber corner bumpers (stopping cleanly at lid seam Z=0.295)
    for sx in (-0.268, 0.268):
        for sy in (-0.562, 0.562):
            add_beveled_box(bm_rb, (sx, sy, 0.155), (0.064, 0.076, 0.278), bevel=0.008, segs=1)
    # 3 fixed barrel hinge mounts & brass pins along rear (+X) at X=+0.296, Z=0.298
    for hy in (-0.38, 0.0, 0.38):
        add_beveled_box(bm_dk, (0.285, hy, 0.268), (0.026, 0.11, 0.052), bevel=0.004)
        add_cylinder(bm_br, (0.296, hy, 0.298), 0.014, 0.014, 0.115, segs=12, rot_xyz=(math.pi * 0.5, 0.0, 0.0))
    # Front (-X): lower clasp plates + recessed electronic security keypad lock
    for ly in (-0.34, 0.34):
        add_beveled_box(bm_dk, (-0.286, ly, 0.252), (0.026, 0.084, 0.074), bevel=0.004, segs=1)
        add_beveled_box(bm_br, (-0.298, ly, 0.252), (0.014, 0.044, 0.052), bevel=0.003, segs=1)
    add_beveled_box(bm_dk, (-0.286, 0.0, 0.220), (0.028, 0.22, 0.115), bevel=0.006)
    add_beveled_box(bm_ds, (-0.296, 0.0, 0.220), (0.016, 0.16, 0.072), bevel=0.004)
    add_beveled_box(bm_cy, (-0.302, -0.038, 0.236), (0.008, 0.036, 0.018), bevel=0.002, segs=1)
    add_beveled_box(bm_am, (-0.302, 0.038, 0.236), (0.008, 0.026, 0.018), bevel=0.002, segs=1)
    # End forged steel carry bail handles (-Y and +Y)
    for sy_s in (-1.0, 1.0):
        add_beveled_box(bm_dk, (0.0, sy_s * 0.582, 0.180), (0.24, 0.026, 0.068), bevel=0.005)
        add_cylinder(bm_ds, (0.0, sy_s * 0.596, 0.180), 0.013, 0.013, 0.18, segs=10, rot_xyz=(0.0, math.pi * 0.5, 0.0))

    # === ANIMATED LID (`pr_lid`, hinged at rear +X barrel pins X=+0.296, Z=0.298, swings +96 deg around +Y) ===
    # Weatherproof rubber rim seal gasket around lid perimeter (open-center ring!)
    add_hollow_box(
        lid_rb, None, (0.0, 0.0, 0.305), (0.578, 1.168, 0.020),
        wall=0.052, bevel=0.004, rot_xyz=(math.pi, 0.0, 0.0), open_bottom=True,
    )
    # Hollow stepped beveled heavy durasteel lid (Z=0.312..0.396, recessed underside facing -Z!)
    add_hollow_prism(
        lid_ds, lid_dk, (0.0, 0.0, 0.354),
        rect_pts_2d(0.52, 1.11), rect_pts_2d(0.58, 1.17), rect_pts_2d(0.47, 1.06),
        height=0.084, floor_thick=0.028, bevel=0.010, rot_xyz=(math.pi, 0.0, 0.0), uv_scale=0.85,
    )
    # 3 forged transverse armor lid straps + stacking cleats + underside reinforcement bars
    for sy in (-0.36, 0.0, 0.36):
        add_beveled_box(lid_dk, (0.0, sy, 0.365), (0.56, 0.072, 0.072), bevel=0.008)
        add_beveled_box(lid_br, (0.0, sy, 0.400), (0.36, 0.036, 0.012), bevel=0.003, segs=1)
    # Upper corner bumper caps on lid
    for sx in (-0.268, 0.268):
        for sy in (-0.562, 0.562):
            add_beveled_box(lid_rb, (sx, sy, 0.342), (0.064, 0.076, 0.088), bevel=0.008, segs=1)
    # Front (-X) upper clasp buckles + rear (+X) moving hinge arms
    for ly in (-0.34, 0.34):
        add_beveled_box(lid_dk, (-0.286, ly, 0.334), (0.026, 0.084, 0.056), bevel=0.004, segs=1)
        add_beveled_box(lid_br, (-0.298, ly, 0.330), (0.014, 0.044, 0.046), bevel=0.003, segs=1)
    for hy in (-0.38, 0.0, 0.38):
        add_beveled_box(lid_dk, (0.285, hy, 0.326), (0.028, 0.066, 0.052), bevel=0.004)

    lid_obj = make_hinged_lid_obj(
        "pr_lid",
        [
            (lid_ds, c.get("durasteel"), False),
            (lid_dk, c.get("dark_chassis"), False),
            (lid_br, c.get("aged_brass"), False),
            (lid_rb, c.get("rubber_trim"), False),
        ],
        pivot=(0.296, 0.0, 0.298),
        hinge_axis=(0.0, 1.0, 0.0),
        open_deg=96.0,
    )

    return [
        make_mesh_obj("lkr_ol", bm_ol, c.get("republic_olive")),
        make_mesh_obj("lkr_ds", bm_ds, c.get("durasteel")),
        make_mesh_obj("lkr_dk", bm_dk, c.get("dark_chassis")),
        make_mesh_obj("lkr_br", bm_br, c.get("aged_brass")),
        make_mesh_obj("lkr_rb", bm_rb, c.get("rubber_trim")),
        make_mesh_obj("lkr_cy", bm_cy, c.get("led_cyan")),
        make_mesh_obj("lkr_am", bm_am, c.get("led_amber")),
        lid_obj,
    ]


# ---------------------------------------------------------------------------
# 4. pr_env_kolto.glb — Remastered 3951 BBY Republic / Manaan Kolto Tank Column
#    Vanilla plc_kolp1 / plc_kolp2: X=[-0.54,0.54], Y=[-0.50,0.50], Z=[0,2.22], front -Y
#    Console-grade sleek ceramic-alloy & durasteel medical manifolds, braided kolto feed hoses,
#    translucent aquamarine Manaan Kolto core w/ internal breather cradle, cool bio-vitals pad!
# ---------------------------------------------------------------------------

def build_env_kolto(c: StarWarsMaterialCache) -> list[bpy.types.Object]:
    bm_mc, bm_ds, bm_dk, bm_br, bm_rb = bmesh.new(), bmesh.new(), bmesh.new(), bmesh.new(), bmesh.new()
    bm_core, bm_glass, bm_scr, bm_cy, bm_em = bmesh.new(), bmesh.new(), bmesh.new(), bmesh.new(), bmesh.new()

    # Sleek stepped floor anchor plinth & lower medical pump collar (Z=0.0..0.38)
    base_prof = [
        (0.50, 0.00), (0.50, 0.08), (0.47, 0.12), (0.47, 0.22),
        (0.43, 0.26), (0.43, 0.34), (0.40, 0.37),
    ]
    add_lathe(bm_dk, base_prof, segs=32)
    add_torus_ring(bm_mc, (0.0, 0.0, 0.16), 0.468, 0.022, major_segs=32, minor_segs=10)
    add_torus_ring(bm_br, (0.0, 0.0, 0.26), 0.438, 0.014, major_segs=32, minor_segs=8)
    add_torus_ring(bm_rb, (0.0, 0.0, 0.368), 0.404, 0.014, major_segs=32, minor_segs=8)

    # Internal suspended medical hardware visible cleanly inside the translucent Manaan Kolto chamber:
    # bottom brass aeration diffuser ring + breather anchor pedestal + dual feed risers + suspended breather cradle
    add_torus_ring(bm_br, (0.0, 0.0, 0.43), 0.26, 0.020, major_segs=24, minor_segs=8)
    add_cylinder(bm_dk, (0.0, 0.0, 0.42), 0.15, 0.13, 0.08, segs=20)
    for tx in (-0.13, 0.13):
        add_cylinder(bm_ds, (tx, 0.15, 1.12), 0.015, 0.015, 1.44, segs=10)
    # Suspended internal breather mask & shoulder restraint collar hovering inside fluid (Z=1.36..1.66)
    add_torus_ring(bm_ds, (0.0, 0.0, 1.78), 0.24, 0.014, major_segs=24, minor_segs=8)
    add_cylinder(bm_dk, (0.0, 0.0, 1.56), 0.095, 0.080, 0.11, segs=16)
    add_beveled_box(bm_br, (0.0, -0.07, 1.54), (0.075, 0.055, 0.055), bevel=0.008)
    for sx in (-0.15, 0.15):
        add_tube_between(bm_ds, (sx, 0.04, 1.78), (sx * 0.72, 0.0, 1.46), 0.014, segs=8)
    add_torus_ring(bm_mc, (0.0, 0.0, 1.38), 0.16, 0.013, major_segs=20, minor_segs=8)

    # Multi-layered glowing aquamarine-teal Manaan Kolto fluid column & smooth translucent glass (Z=0.37..1.88)
    add_cylinder(bm_core, (0.0, 0.0, 1.125), 0.335, 0.335, 1.48, segs=32, cyl_uv=True)
    add_cylinder(bm_glass, (0.0, 0.0, 1.125), 0.394, 0.394, 1.52, segs=32, cyl_uv=True)

    # 4 sculpted beveled vertical containment ribs (at 45 deg diagonals) w/ ceramic armor caps & brass hoops
    for k in range(4):
        ang = k * math.pi * 0.5 + math.pi * 0.25
        ca, sa = math.cos(ang), math.sin(ang)
        add_beveled_box(bm_mc, (ca * 0.428, sa * 0.428, 1.13), (0.068, 0.056, 1.56), bevel=0.010, rot_xyz=(0.0, 0.0, ang))
        add_beveled_box(bm_dk, (ca * 0.456, sa * 0.456, 1.13), (0.026, 0.032, 1.48), bevel=0.005, rot_xyz=(0.0, 0.0, ang))
        add_beveled_box(bm_dk, (ca * 0.464, sa * 0.464, 0.34), (0.085, 0.075, 0.12), bevel=0.008, rot_xyz=(0.0, 0.0, ang))
        add_beveled_box(bm_dk, (ca * 0.454, sa * 0.454, 1.90), (0.080, 0.070, 0.10), bevel=0.008, rot_xyz=(0.0, 0.0, ang))
    for rz in (0.76, 1.50):
        add_torus_ring(bm_br, (0.0, 0.0, rz), 0.415, 0.013, major_segs=32, minor_segs=8)

    # Swept braided kolto circulation feed hoses & pressure regulator valves on +/-X flanks!
    for sign in (-1.0, 1.0):
        hose_pts = [
            (sign * 0.42, 0.0, 0.28),
            (sign * 0.49, 0.0, 0.42),
            (sign * 0.49, 0.0, 1.12),
            (sign * 0.48, 0.0, 1.78),
            (sign * 0.41, 0.0, 1.93),
        ]
        add_swept_polyline(bm_rb, hose_pts, 0.034, 0.034, up_hint=(0.0, 1.0, 0.0))
        add_cylinder(bm_br, (sign * 0.49, 0.0, 0.72), 0.032, 0.032, 0.10, segs=12)
        add_torus_ring(bm_br, (sign * 0.525, 0.0, 0.72), 0.048, 0.009, major_segs=16, minor_segs=6, rot_xyz=(0.0, math.pi * 0.5, 0.0))
        # Illuminated vertical side medical telemetry strip matching console aesthetic
        add_beveled_box(bm_dk, (sign * 0.44, -0.14, 1.12), (0.022, 0.036, 0.62), bevel=0.004, rot_xyz=(0.0, 0.0, -sign * 0.30))
        add_beveled_box(bm_em if sign > 0 else bm_cy, (sign * 0.452, -0.145, 1.12), (0.008, 0.014, 0.52), bevel=0.002, segs=1, rot_xyz=(0.0, 0.0, -sign * 0.30))

    # Console-grade hooded Republic medical vitals readout pad cleanly mounted on front (-Y)
    tilt = -0.34
    add_beveled_box(bm_dk, (0.0, -0.435, 0.54), (0.40, 0.13, 0.31), bevel=0.016, rot_xyz=(tilt, 0.0, 0.0))
    add_beveled_box(bm_mc, (0.0, -0.455, 0.685), (0.42, 0.16, 0.036), bevel=0.008, rot_xyz=(tilt, 0.0, 0.0))
    add_quad_panel(bm_scr, (0.0, -0.503, 0.554), 0.31, 0.21, rot_xyz=(tilt, 0.0, 0.0))
    add_beveled_box(bm_em, (-0.11, -0.495, 0.425), (0.042, 0.010, 0.014), bevel=0.002, segs=1, rot_xyz=(tilt, 0.0, 0.0))
    add_beveled_box(bm_cy, (0.11, -0.495, 0.425), (0.042, 0.010, 0.014), bevel=0.002, segs=1, rot_xyz=(tilt, 0.0, 0.0))

    # Sleek multi-tiered ceramic & durasteel upper medical manifold crown (Z=1.88..2.22)
    cap_prof = [
        (0.40, 1.88), (0.45, 1.91), (0.45, 1.99), (0.41, 2.04),
        (0.36, 2.09), (0.30, 2.13), (0.23, 2.165), (0.17, 2.185),
    ]
    add_lathe(bm_mc, cap_prof, segs=32)
    add_torus_ring(bm_rb, (0.0, 0.0, 1.885), 0.408, 0.014, major_segs=32, minor_segs=8)
    add_torus_ring(bm_cy, (0.0, 0.0, 2.005), 0.432, 0.009, major_segs=32, minor_segs=8)
    add_cylinder(bm_br, (0.0, 0.0, 2.202), 0.145, 0.118, 0.044, segs=24)

    return [
        make_mesh_obj("kolto_mc", bm_mc, c.get("med_ceramic"), smooth=True),
        make_mesh_obj("kolto_ds", bm_ds, c.get("durasteel"), smooth=True),
        make_mesh_obj("kolto_dk", bm_dk, c.get("dark_chassis"), smooth=True),
        make_mesh_obj("kolto_br", bm_br, c.get("aged_brass"), smooth=True),
        make_mesh_obj("kolto_rb", bm_rb, c.get("rubber_trim"), smooth=True),
        make_mesh_obj("kolto_core", bm_core, c.get("kolto_core"), smooth=True),
        make_mesh_obj("kolto_glass", bm_glass, c.get("kolto_glass"), smooth=True),
        make_mesh_obj("kolto_scr", bm_scr, c.get("lab_screen")),
        make_mesh_obj("kolto_cy", bm_cy, c.get("led_cyan"), smooth=True),
        make_mesh_obj("kolto_em", bm_em, c.get("led_emerald")),
    ]


# ---------------------------------------------------------------------------
# 5. pr_env_cantina_tbl.glb — Old Republic / Manaan Pedestal Cantina Table
#    Vanilla plc_mantab2: X=[-0.74,0.74], Y=[-0.73,0.75], Z=[0,0.75], FLUSH TOP
#    (ZERO garish cyan neon ring, ZERO protruding center dome!)
# ---------------------------------------------------------------------------

def build_env_cantina_tbl(c: StarWarsMaterialCache) -> list[bpy.types.Object]:
    bm_ds, bm_dk, bm_br, bm_rb = bmesh.new(), bmesh.new(), bmesh.new(), bmesh.new()

    # Weighted 32-segment lathe-turned sculpted Old Republic pedestal (Z=0.0..0.67)
    ped_prof = [
        (0.38, 0.00), (0.38, 0.04), (0.33, 0.08), (0.24, 0.13),
        (0.19, 0.22), (0.175, 0.36), (0.22, 0.54), (0.32, 0.64), (0.38, 0.67),
    ]
    add_lathe(bm_dk, ped_prof, segs=32)
    # 8 vertical fluted architectural steel ribs around the tapered pedestal column
    for k in range(8):
        ang = k * math.pi * 0.25
        ca, sa = math.cos(ang), math.sin(ang)
        add_tube_between(bm_ds, (ca * 0.24, sa * 0.24, 0.10), (ca * 0.34, sa * 0.34, 0.65), 0.022, segs=8)
        # Under-table cantilever support ribs
        add_tube_between(bm_dk, (ca * 0.28, sa * 0.28, 0.62), (ca * 0.64, sa * 0.64, 0.685), 0.020, segs=8)
    # Subtle tarnished-brass architectural collar rings on base & pedestal waist
    add_torus_ring(bm_br, (0.0, 0.0, 0.085), 0.325, 0.012, major_segs=32, minor_segs=8)
    add_torus_ring(bm_br, (0.0, 0.0, 0.36), 0.184, 0.011, major_segs=32, minor_segs=8)

    # 32-segment sleek chamfered Old Republic circular tabletop (FLUSH at Z=0.75 m, zero coplanar Z-fighting!)
    top_prof = [
        (0.64, 0.675), (0.715, 0.695), (0.738, 0.720), (0.738, 0.738), (0.715, 0.748),
    ]
    add_lathe(bm_ds, top_prof, segs=32)
    # Dark beveled edge bumper groove around rim (authentic Star Wars trim, NOT neon!)
    add_torus_ring(bm_rb, (0.0, 0.0, 0.728), 0.734, 0.010, major_segs=36, minor_segs=8)
    # Cleanly proud (+2.5mm) tarnished-brass & slate center coaster medallion & concentric trim ring
    add_cylinder(bm_dk, (0.0, 0.0, 0.7485), 0.215, 0.205, 0.005, segs=32)
    add_torus_ring(bm_br, (0.0, 0.0, 0.7505), 0.215, 0.0045, major_segs=32, minor_segs=6)
    add_torus_ring(bm_br, (0.0, 0.0, 0.7495), 0.56, 0.0045, major_segs=36, minor_segs=6)

    return [
        make_mesh_obj("tbl_ds", bm_ds, c.get("durasteel"), smooth=True),
        make_mesh_obj("tbl_dk", bm_dk, c.get("dark_chassis"), smooth=True),
        make_mesh_obj("tbl_br", bm_br, c.get("aged_brass"), smooth=True),
        make_mesh_obj("tbl_rb", bm_rb, c.get("rubber_trim"), smooth=True),
    ]


# ---------------------------------------------------------------------------
# 6. pr_env_workbench.glb — Armorer / Mechanical Upgrade Workbench (`plc_reptab2` ONLY!)
#    Vanilla plc_reptab2: X=[-1.15,1.00], Y=[-0.55,0.45], Z=[0,1.65], front -Y
#    Unmistakable heavy gunmetal armorer aesthetic: bench vise, plasma-welder boom,
#    warm amber weapon-calibration schematics (`wb_screen`), tool chest & fuel canisters!
# ---------------------------------------------------------------------------

def build_env_workbench(c: StarWarsMaterialCache) -> list[bpy.types.Object]:
    bm_ds, bm_dk, bm_br, bm_rb, bm_ol = bmesh.new(), bmesh.new(), bmesh.new(), bmesh.new(), bmesh.new()
    bm_scr, bm_am = bmesh.new(), bmesh.new()

    # Heavy H-frame durasteel bench legs & diagonal corner gussets (X=-0.98..+0.94, Y=-0.46..+0.40)
    for sx in (-0.94, 0.90):
        add_beveled_box(bm_dk, (sx, -0.03, 0.035), (0.14, 0.84, 0.07), bevel=0.010)
        for sy in (-0.39, 0.33):
            add_beveled_box(bm_dk, (sx, sy, 0.44), (0.095, 0.095, 0.78), bevel=0.010)
        add_beveled_box(bm_ds, (sx, -0.03, 0.24), (0.07, 0.72, 0.065), bevel=0.008)
        add_tube_between(bm_ds, (sx, -0.35, 0.25), (sx, 0.29, 0.76), 0.022, segs=8)

    # Lower slatted steel stowage shelf (Z=0.22) with stowed olive armorer's chest & welding fuel canisters
    add_beveled_box(bm_dk, (-0.02, -0.03, 0.22), (1.76, 0.74, 0.045), bevel=0.008)
    add_beveled_box(bm_ol, (-0.48, -0.02, 0.39), (0.58, 0.44, 0.30), bevel=0.014)
    add_beveled_box(bm_br, (-0.48, -0.245, 0.42), (0.18, 0.02, 0.05), bevel=0.004)
    for py in (-0.14, 0.10):
        add_cylinder(bm_ds, (0.38, py, 0.34), 0.085, 0.085, 0.56, segs=18, rot_xyz=(0.0, math.pi * 0.5, 0.0))
        add_cylinder(bm_br, (0.68, py, 0.34), 0.052, 0.036, 0.07, segs=14, rot_xyz=(0.0, math.pi * 0.5, 0.0))
        for cx in (0.20, 0.54):
            add_beveled_box(bm_dk, (cx, py, 0.28), (0.04, 0.19, 0.09), bevel=0.006)

    # Heavy beveled gunmetal/durasteel main workdeck (Z=0.80..0.88, X=[-1.06,+0.98], Y=[-0.50,+0.42])
    add_beveled_box(bm_dk, (-0.04, -0.04, 0.84), (2.04, 0.92, 0.085), bevel=0.016)
    add_beveled_box(bm_ds, (-0.04, -0.04, 0.882), (1.96, 0.84, 0.012), bevel=0.004, segs=1)
    # Rear tool backsplash rail & brass magnetic tool strip (Z=0.88..1.06 at Y=+0.39)
    add_beveled_box(bm_dk, (-0.04, 0.385, 0.97), (2.02, 0.06, 0.18), bevel=0.010)
    add_beveled_box(bm_br, (0.24, 0.348, 0.995), (1.12, 0.02, 0.026), bevel=0.004)

    # Anti-static dark rubber workmat + warm-amber weapon-calibration emitter pad on left-center work surface
    add_beveled_box(bm_rb, (-0.24, -0.08, 0.892), (1.12, 0.62, 0.014), bevel=0.004, segs=1)
    add_beveled_box(bm_dk, (-0.42, -0.08, 0.902), (0.52, 0.38, 0.014), bevel=0.004, segs=1)
    add_quad_panel(bm_scr, (-0.42, -0.08, 0.911), 0.45, 0.31, rot_xyz=(-math.pi * 0.5, 0.0, 0.0))
    # Corner brass weapon-jig clamp blocks flanking the calibration pad
    for jx in (-0.66, -0.18):
        add_beveled_box(bm_br, (jx, -0.08, 0.922), (0.042, 0.12, 0.032), bevel=0.004)

    # Benchtop mechanical VISE bolted to right front corner (X=+0.74, Y=-0.28, Z=0.88..1.06)
    add_beveled_box(bm_dk, (0.74, -0.28, 0.920), (0.22, 0.24, 0.06), bevel=0.008)
    add_beveled_box(bm_dk, (0.74, -0.22, 0.995), (0.16, 0.06, 0.11), bevel=0.008)
    add_beveled_box(bm_ds, (0.74, -0.34, 0.995), (0.16, 0.055, 0.11), bevel=0.008)
    add_cylinder(bm_br, (0.74, -0.41, 0.975), 0.016, 0.016, 0.14, segs=10, rot_xyz=(math.pi * 0.5, 0.0, 0.0))
    add_cylinder(bm_ds, (0.74, -0.47, 0.975), 0.009, 0.009, 0.18, segs=8, rot_xyz=(0.0, math.pi * 0.5, 0.0))

    # Organized armorer tools, parts trays & articulated plasma-welder calibration arm on rear-right!
    add_cylinder(bm_ds, (0.14, -0.18, 0.911), 0.014, 0.014, 0.28, segs=10, rot_xyz=(0.0, math.pi * 0.5, 0.38))
    add_beveled_box(bm_br, (0.26, -0.13, 0.914), (0.06, 0.055, 0.025), bevel=0.004, rot_xyz=(0.0, 0.0, 0.38))
    add_cylinder(bm_dk, (0.04, 0.08, 0.916), 0.022, 0.018, 0.24, segs=10, rot_xyz=(0.0, math.pi * 0.5, -0.25))
    add_cylinder(bm_br, (0.18, 0.05, 0.916), 0.014, 0.006, 0.07, segs=10, rot_xyz=(0.0, math.pi * 0.5, -0.25))
    for px in (0.48, 0.74):
        add_beveled_box(bm_ol, (px, 0.16, 0.931), (0.22, 0.26, 0.08), bevel=0.008)
        add_beveled_box(bm_dk, (px, 0.16, 0.968), (0.18, 0.22, 0.012), bevel=0.002, segs=1)
    for tx, th in [(-0.08, 0.11), (0.04, 0.13), (0.16, 0.10), (0.28, 0.12)]:
        add_beveled_box(bm_ds, (tx, 0.335, 0.995), (0.022, 0.018, th), bevel=0.003, segs=1)
    # Articulated right-side plasma-welder / weapon calibration swing arm arching over bench!
    weld_pts = [(0.86, 0.36, 1.02), (0.86, 0.32, 1.38), (0.58, 0.14, 1.46), (0.34, -0.02, 1.32)]
    add_swept_polyline(bm_dk, weld_pts, 0.038, 0.038, up_hint=(0.0, 1.0, 0.0))
    add_cylinder(bm_br, (0.31, -0.04, 1.27), 0.028, 0.012, 0.11, segs=12, rot_xyz=(0.35, -0.30, 0.0))
    add_cylinder(bm_am, (0.295, -0.05, 1.218), 0.011, 0.008, 0.022, segs=10, rot_xyz=(0.35, -0.30, 0.0))

    # Iconic rear-left ARTICULATED BOOM ARM & HOODED WARM-AMBER ARMORY SCHEMATIC MONITOR!
    arm_pts = [(-0.92, 0.38, 1.00), (-1.04, 0.38, 1.24), (-0.98, 0.35, 1.44), (-0.76, 0.32, 1.44)]
    add_swept_polyline(bm_dk, arm_pts, 0.055, 0.055, up_hint=(0.0, 1.0, 0.0))
    for jp in arm_pts[1:3]:
        add_cylinder(bm_br, jp, 0.042, 0.042, 0.075, segs=14, rot_xyz=(math.pi * 0.5, 0.0, 0.0))
    add_beveled_box(bm_dk, (-0.56, 0.30, 1.43), (0.56, 0.12, 0.40), bevel=0.016, rot_xyz=(-0.14, 0.0, 0.16))
    add_beveled_box(bm_ds, (-0.56, 0.25, 1.615), (0.58, 0.17, 0.036), bevel=0.008, rot_xyz=(-0.14, 0.0, 0.16))
    add_quad_panel(bm_scr, (-0.57, 0.236, 1.436), 0.48, 0.32, rot_xyz=(-0.14, 0.0, 0.16))
    # Warm amber power-status strips along front armorer lip (ZERO cool cyan!)
    add_beveled_box(bm_am, (-0.70, -0.502, 0.845), (0.18, 0.012, 0.016), bevel=0.002, segs=1)
    add_beveled_box(bm_br, (-0.48, -0.502, 0.845), (0.09, 0.014, 0.022), bevel=0.003, segs=1)

    return [
        make_mesh_obj("wb_ds", bm_ds, c.get("durasteel")),
        make_mesh_obj("wb_dk", bm_dk, c.get("dark_chassis")),
        make_mesh_obj("wb_br", bm_br, c.get("aged_brass"), smooth=True),
        make_mesh_obj("wb_rb", bm_rb, c.get("rubber_trim")),
        make_mesh_obj("wb_ol", bm_ol, c.get("republic_olive")),
        make_mesh_obj("wb_scr", bm_scr, c.get("wb_screen")),
        make_mesh_obj("wb_am", bm_am, c.get("led_amber")),
    ]


# ---------------------------------------------------------------------------
# 6B. pr_env_lab_station.glb — Republic Med-Bay Biochemical Lab Station (`plc_reptab1`!)
#     Vanilla plc_reptab1: X=[-1.15,1.00], Y=[-0.55,0.45], Z=[0,1.65], front -Y
#     Clean sleek Republic ceramic-alloy casing matching pr_env_comp_pnl, dual glass Kolto
#     synthesis/centrifuge cylinders, backlit cyan/emerald reagent vial rack, articulated
#     optical micro-scanner arm & cool cyan/teal bio-readout screen!
# ---------------------------------------------------------------------------

def build_env_lab_station(c: StarWarsMaterialCache) -> list[bpy.types.Object]:
    bm_mc, bm_sb, bm_ds, bm_dk, bm_br = bmesh.new(), bmesh.new(), bmesh.new(), bmesh.new(), bmesh.new()
    bm_core, bm_glass, bm_scr, bm_cy, bm_em = bmesh.new(), bmesh.new(), bmesh.new(), bmesh.new(), bmesh.new()

    # Sleek tapered Republic med-bay ceramic twin pedestals (distinct architectural silhouette vs H-frame workbench!)
    for sx in (-0.84, 0.80):
        add_octa_prism(bm_dk, (sx, -0.04, 0.04), (0.34, 0.84), 0.08, chamfer=0.28, bevel=0.010)
        add_tapered_box(bm_mc, (sx, -0.04, 0.44), (0.28, 0.76), (0.24, 0.68), 0.74, bevel=0.018)
        add_beveled_box(bm_sb, (sx, -0.415, 0.44), (0.14, 0.024, 0.56), bevel=0.006)
    # Recessed lower cryo-reagent storage bay between pedestals (glowing Kolto reserve canisters behind steel rails!)
    add_beveled_box(bm_dk, (-0.02, 0.14, 0.42), (1.36, 0.36, 0.68), bevel=0.012)
    add_beveled_box(bm_ds, (-0.02, -0.02, 0.16), (1.34, 0.52, 0.04), bevel=0.008)
    for rx in (-0.42, -0.14, 0.14, 0.42):
        add_cylinder(bm_core, (rx, -0.02, 0.38), 0.068, 0.068, 0.36, segs=18, cyl_uv=True)
        add_cylinder(bm_glass, (rx, -0.02, 0.38), 0.082, 0.082, 0.38, segs=18, cyl_uv=True)
        add_cylinder(bm_ds, (rx, -0.02, 0.58), 0.086, 0.072, 0.045, segs=16)
        add_cylinder(bm_dk, (rx, -0.02, 0.19), 0.086, 0.086, 0.036, segs=16)
    add_cylinder(bm_ds, (-0.02, -0.16, 0.40), 0.014, 0.014, 1.38, segs=10, rot_xyz=(0.0, math.pi * 0.5, 0.0))

    # Clean Republic white/ceramic-alloy & slate-trimmed chemical counter deck (Z=0.80..0.885)
    add_beveled_box(bm_mc, (-0.04, -0.04, 0.842), (2.06, 0.92, 0.085), bevel=0.018)
    add_beveled_box(bm_sb, (-0.04, -0.04, 0.885), (1.92, 0.78, 0.010), bevel=0.003, segs=1)
    # Sleek curved rear med-bay header manifold backsplash (Z=0.88..1.10 at Y=+0.36)
    add_beveled_box(bm_mc, (-0.04, 0.365, 0.99), (2.02, 0.11, 0.22), bevel=0.014)
    add_beveled_box(bm_cy, (-0.04, 0.308, 1.045), (1.68, 0.010, 0.014), bevel=0.002, segs=1)

    # Flush backlit biochemical analysis tray on left-center counter (`lab_screen`, cool cyan/emerald!)
    add_beveled_box(bm_dk, (-0.38, -0.10, 0.896), (0.56, 0.40, 0.014), bevel=0.004, segs=1)
    add_quad_panel(bm_scr, (-0.38, -0.10, 0.905), 0.49, 0.33, rot_xyz=(-math.pi * 0.5, 0.0, 0.0))

    # RIGHT DECK: Dual Glass Kolto Distillation / Centrifuge Synthesis Cylinders + Backlit 6-Vial Reagent Rack!
    add_beveled_box(bm_dk, (0.54, 0.08, 0.918), (0.66, 0.42, 0.056), bevel=0.010)
    for cx in (0.36, 0.72):
        add_cylinder(bm_ds, (cx, 0.10, 0.96), 0.115, 0.105, 0.045, segs=22)
        add_cylinder(bm_core, (cx, 0.10, 1.24), 0.082, 0.082, 0.48, segs=22, cyl_uv=True)
        add_cylinder(bm_glass, (cx, 0.10, 1.24), 0.102, 0.102, 0.51, segs=22, cyl_uv=True)
        add_cylinder(bm_mc, (cx, 0.10, 1.52), 0.112, 0.086, 0.065, segs=22)
        add_torus_ring(bm_br, (cx, 0.10, 1.24), 0.106, 0.008, major_segs=22, minor_segs=6)
    # Overhead glass/brass distillation condenser bridge connecting the twin Kolto columns!
    bridge_pts = [(0.36, 0.10, 1.54), (0.42, 0.10, 1.62), (0.66, 0.10, 1.62), (0.72, 0.10, 1.54)]
    add_swept_polyline(bm_br, bridge_pts, 0.022, 0.022, up_hint=(0.0, 1.0, 0.0))

    # Front-right Backlit 6-Vial Kolto / Medpac Reagent Rack (X=+0.22..+0.84, Y=-0.30)
    add_beveled_box(bm_ds, (0.54, -0.30, 0.916), (0.58, 0.14, 0.044), bevel=0.006)
    add_beveled_box(bm_mc, (0.54, -0.30, 1.015), (0.56, 0.10, 0.016), bevel=0.003, segs=1)
    for sx in (0.28, 0.80):
        add_cylinder(bm_ds, (sx, -0.30, 0.97), 0.012, 0.012, 0.10, segs=10)
    for vi in range(6):
        vx = 0.34 + vi * 0.08
        vbm = bm_cy if (vi % 2 == 0) else bm_em
        add_cylinder(vbm, (vx, -0.30, 0.985), 0.018, 0.018, 0.115, segs=12)
        add_cylinder(bm_glass, (vx, -0.30, 0.995), 0.023, 0.023, 0.14, segs=12)
        add_cylinder(bm_br, (vx, -0.30, 1.068), 0.020, 0.018, 0.016, segs=10)

    # CENTER-LEFT: Articulated Optical Micro-Scanner Arm hovering cleanly over synthesis dish!
    scan_pts = [(0.02, 0.34, 1.06), (0.02, 0.28, 1.38), (-0.06, 0.04, 1.44), (-0.12, -0.08, 1.24)]
    add_swept_polyline(bm_mc, scan_pts, 0.042, 0.042, up_hint=(0.0, 1.0, 0.0))
    add_cylinder(bm_dk, (-0.12, -0.08, 1.20), 0.056, 0.042, 0.09, segs=16)
    add_torus_ring(bm_em, (-0.12, -0.08, 1.158), 0.036, 0.008, major_segs=16, minor_segs=6)

    # REAR-LEFT: Console-grade Hooded Republic Bio-Diagnostic Display (`lab_screen`, matching pr_env_comp_pnl!)
    arm_pts = [(-0.90, 0.36, 1.02), (-1.02, 0.35, 1.26), (-0.94, 0.33, 1.45), (-0.76, 0.30, 1.45)]
    add_swept_polyline(bm_sb, arm_pts, 0.058, 0.058, up_hint=(0.0, 1.0, 0.0))
    add_beveled_box(bm_dk, (-0.56, 0.28, 1.44), (0.58, 0.12, 0.40), bevel=0.016, rot_xyz=(-0.14, 0.0, 0.14))
    add_beveled_box(bm_mc, (-0.56, 0.23, 1.622), (0.60, 0.18, 0.038), bevel=0.008, rot_xyz=(-0.14, 0.0, 0.14))
    add_quad_panel(bm_scr, (-0.57, 0.216, 1.446), 0.50, 0.32, rot_xyz=(-0.14, 0.0, 0.14))
    # Front-edge cool cyan & emerald clinical status strips (instantly distinguishable from amber workbench!)
    add_beveled_box(bm_cy, (-0.68, -0.502, 0.842), (0.20, 0.012, 0.016), bevel=0.002, segs=1)
    add_beveled_box(bm_em, (-0.42, -0.502, 0.842), (0.12, 0.012, 0.016), bevel=0.002, segs=1)

    return [
        make_mesh_obj("labst_mc", bm_mc, c.get("med_ceramic")),
        make_mesh_obj("labst_sb", bm_sb, c.get("republic_slate")),
        make_mesh_obj("labst_ds", bm_ds, c.get("durasteel"), smooth=True),
        make_mesh_obj("labst_dk", bm_dk, c.get("dark_chassis")),
        make_mesh_obj("labst_br", bm_br, c.get("aged_brass"), smooth=True),
        make_mesh_obj("labst_core", bm_core, c.get("kolto_core"), smooth=True),
        make_mesh_obj("labst_glass", bm_glass, c.get("kolto_glass"), smooth=True),
        make_mesh_obj("labst_scr", bm_scr, c.get("lab_screen")),
        make_mesh_obj("labst_cy", bm_cy, c.get("led_cyan")),
        make_mesh_obj("labst_em", bm_em, c.get("led_emerald")),
    ]


# ---------------------------------------------------------------------------
# 6C. pr_env_kolto_tank.glb — Harbinger / Republic Med-Bay Upright Kolto Tank + Lifter Gantry!
#     Vanilla plc_koltank: X=[-0.72,+0.68], Y=[-1.33,+1.93], Z=[0,+2.75], front -Y (19 inst in 152har!)
#     Exact vanilla spatial layout: tall glass Kolto chamber centered at Y=+1.08 (Z=0..2.28),
#     heavy cantilevered medical crane gantry & vitals console at Y=-0.62 arching overhead to Z=2.74!
# ---------------------------------------------------------------------------

def build_env_kolto_tank(c: StarWarsMaterialCache) -> list[bpy.types.Object]:
    bm_mc, bm_sb, bm_ds, bm_dk, bm_br, bm_rb = (
        bmesh.new(), bmesh.new(), bmesh.new(), bmesh.new(), bmesh.new(), bmesh.new()
    )
    bm_core, bm_glass, bm_scr, bm_cy, bm_em = (
        bmesh.new(), bmesh.new(), bmesh.new(), bmesh.new(), bmesh.new()
    )

    # 1. Grounded Beveled Med-Bay Floor Deck Plinth uniting front gantry & rear Kolto chamber (Z=0..0.14)
    add_beveled_box(bm_dk, (0.0, 0.20, 0.055), (1.30, 2.86, 0.11), bevel=0.016)
    add_beveled_box(bm_rb, (0.0, -0.52, 0.112), (1.16, 1.32, 0.016), bevel=0.004, segs=1)
    add_beveled_box(bm_mc, (0.0, 1.08, 0.115), (1.24, 1.24, 0.09), bevel=0.016)

    # 2. Tall Upright Manaan Kolto Immersion Chamber centered at (0.0, +1.08, Z=0.14..2.28)
    ty = 1.08
    # Lower stepped ceramic/durasteel pump plinth & brass collar (Z=0.14..0.38)
    t_bot = [(0.56, 0.14), (0.56, 0.22), (0.52, 0.28), (0.50, 0.36)]
    add_lathe(bm_dk, t_bot, segs=32, center=(0.0, ty, 0.0))
    add_torus_ring(bm_br, (0.0, ty, 0.26), 0.535, 0.016, major_segs=32, minor_segs=8)
    add_torus_ring(bm_rb, (0.0, ty, 0.362), 0.495, 0.014, major_segs=32, minor_segs=8)

    # Internal suspended medical breather mask, patient shoulder cradle, aeration ring & feed risers
    add_torus_ring(bm_br, (0.0, ty, 0.42), 0.30, 0.022, major_segs=24, minor_segs=8)
    add_cylinder(bm_dk, (0.0, ty, 0.40), 0.18, 0.15, 0.08, segs=20)
    for tx in (-0.16, 0.16):
        add_cylinder(bm_ds, (tx, ty + 0.18, 1.18), 0.018, 0.018, 1.62, segs=10)
    add_torus_ring(bm_ds, (0.0, ty, 1.92), 0.28, 0.016, major_segs=24, minor_segs=8)
    add_cylinder(bm_dk, (0.0, ty, 1.66), 0.105, 0.088, 0.12, segs=16)
    add_beveled_box(bm_br, (0.0, ty - 0.08, 1.64), (0.085, 0.06, 0.06), bevel=0.008)
    for sx in (-0.18, 0.18):
        add_tube_between(bm_ds, (sx, ty + 0.04, 1.92), (sx * 0.72, ty, 1.52), 0.016, segs=8)
    add_torus_ring(bm_mc, (0.0, ty, 1.46), 0.18, 0.015, major_segs=20, minor_segs=8)

    # Luminous aquamarine-teal Manaan Kolto fluid column & smooth translucent outer glass (Z=0.36..2.04)
    add_cylinder(bm_core, (0.0, ty, 1.20), 0.395, 0.395, 1.64, segs=32, cyl_uv=True)
    add_cylinder(bm_glass, (0.0, ty, 1.20), 0.468, 0.468, 1.68, segs=32, cyl_uv=True)

    # 4 heavy beveled chamfered corner support stanchions + brass hoops + side telemetry strips
    for k in range(4):
        ang = k * math.pi * 0.5 + math.pi * 0.25
        ca, sa = math.cos(ang), math.sin(ang)
        add_beveled_box(bm_mc, (ca * 0.535, ty + sa * 0.535, 1.20), (0.085, 0.072, 1.78), bevel=0.012, rot_xyz=(0.0, 0.0, ang))
        add_beveled_box(bm_dk, (ca * 0.572, ty + sa * 0.572, 1.20), (0.032, 0.038, 1.68), bevel=0.006, rot_xyz=(0.0, 0.0, ang))
    for rz in (0.82, 1.58):
        add_torus_ring(bm_br, (0.0, ty, rz), 0.492, 0.014, major_segs=32, minor_segs=8)
    for sign in (-1.0, 1.0):
        add_beveled_box(bm_cy if sign < 0 else bm_em, (sign * 0.545, ty - 0.18, 1.20), (0.010, 0.018, 0.72), bevel=0.002, segs=1)

    # Upper beveled ceramic/durasteel tank manifold cap (Z=2.04..2.30)
    t_top = [(0.50, 2.04), (0.55, 2.08), (0.55, 2.18), (0.46, 2.24), (0.34, 2.28)]
    add_lathe(bm_mc, t_top, segs=32, center=(0.0, ty, 0.0))
    add_torus_ring(bm_rb, (0.0, ty, 2.045), 0.495, 0.014, major_segs=32, minor_segs=8)
    add_torus_ring(bm_cy, (0.0, ty, 2.195), 0.515, 0.010, major_segs=32, minor_segs=8)

    # 3. Cantilevered Republic Medical Lifter Gantry & Vitals Console at Y=-0.64 arching overhead to Y=+1.78!
    # Tapered heavy gantry pylon tower rising cleanly at (0.0, -0.64, Z=0.10..2.66)
    add_tapered_box(bm_sb, (0.0, -0.64, 0.52), (0.54, 0.58), (0.44, 0.44), 0.84, bevel=0.018)
    add_tapered_box(bm_mc, (0.0, -0.66, 1.72), (0.42, 0.40), (0.36, 0.36), 1.68, bevel=0.016)
    # Rotary hydraulic lifter winch drum (matching vanilla Cylinder95 silhouette at Z=1.64!)
    add_cylinder(bm_dk, (0.0, -0.58, 1.64), 0.21, 0.21, 0.54, segs=22, rot_xyz=(0.0, math.pi * 0.5, 0.0))
    for sx in (-0.28, 0.28):
        add_cylinder(bm_br, (sx, -0.58, 1.64), 0.16, 0.14, 0.045, segs=18, rot_xyz=(0.0, math.pi * 0.5, 0.0))

    # Swept cantilevered overhead gantry crane spine spanning from pylon (Y=-0.72, Z=2.50) over tank crown (Y=+1.08) to rear anchor (+1.74)!
    gantry_pts = [
        (0.0, -0.68, 2.44),
        (0.0, -0.44, 2.60),
        (0.0, 0.32, 2.58),
        (0.0, 1.08, 2.50),
        (0.0, 1.74, 2.44),
    ]
    add_swept_polyline(bm_dk, gantry_pts, 0.28, 0.24, up_hint=(1.0, 0.0, 0.0))
    # Overhead hydraulic docking piston coupling gantry cleanly into top of Kolto tank (Y=+1.08, Z=2.26..2.52)
    add_cylinder(bm_ds, (0.0, ty, 2.39), 0.16, 0.14, 0.26, segs=20)
    add_torus_ring(bm_br, (0.0, ty, 2.34), 0.17, 0.015, major_segs=20, minor_segs=6)
    # Twin curved braided kolto circulation hoses looping smoothly from gantry tower into tank crown!
    for sx in (-0.22, 0.22):
        h_pts = [
            (sx, -0.46, 1.92),
            (sx, -0.18, 2.42),
            (sx, 0.44, 2.44),
            (sx * 1.15, 0.96, 2.26),
        ]
        add_swept_polyline(bm_rb, h_pts, 0.036, 0.036, up_hint=(1.0, 0.0, 0.0))

    # Console-grade hooded medical vitals terminal facing -Y on front of gantry pylon (matching pr_env_comp_pnl!)
    tilt = -0.24
    add_beveled_box(bm_dk, (0.0, -0.88, 1.32), (0.52, 0.15, 0.36), bevel=0.016, rot_xyz=(tilt, 0.0, 0.0))
    add_beveled_box(bm_mc, (0.0, -0.92, 1.495), (0.56, 0.20, 0.042), bevel=0.008, rot_xyz=(tilt, 0.0, 0.0))
    add_quad_panel(bm_scr, (0.0, -0.958, 1.334), 0.42, 0.26, rot_xyz=(tilt, 0.0, 0.0))
    add_beveled_box(bm_dk, (0.0, -0.96, 1.11), (0.48, 0.14, 0.045), bevel=0.008, rot_xyz=(-0.50, 0.0, 0.0))
    add_beveled_box(bm_cy, (-0.14, -1.01, 1.13), (0.08, 0.012, 0.014), bevel=0.002, segs=1, rot_xyz=(-0.50, 0.0, 0.0))
    add_beveled_box(bm_em, (0.14, -1.01, 1.13), (0.08, 0.012, 0.014), bevel=0.002, segs=1, rot_xyz=(-0.50, 0.0, 0.0))

    return [
        make_mesh_obj("ktank_mc", bm_mc, c.get("med_ceramic"), smooth=True),
        make_mesh_obj("ktank_sb", bm_sb, c.get("republic_slate")),
        make_mesh_obj("ktank_ds", bm_ds, c.get("durasteel"), smooth=True),
        make_mesh_obj("ktank_dk", bm_dk, c.get("dark_chassis")),
        make_mesh_obj("ktank_br", bm_br, c.get("aged_brass"), smooth=True),
        make_mesh_obj("ktank_rb", bm_rb, c.get("rubber_trim"), smooth=True),
        make_mesh_obj("ktank_core", bm_core, c.get("kolto_core"), smooth=True),
        make_mesh_obj("ktank_glass", bm_glass, c.get("kolto_glass"), smooth=True),
        make_mesh_obj("ktank_scr", bm_scr, c.get("lab_screen")),
        make_mesh_obj("ktank_cy", bm_cy, c.get("led_cyan"), smooth=True),
        make_mesh_obj("ktank_em", bm_em, c.get("led_emerald")),
    ]


# ---------------------------------------------------------------------------
# 7. pr_env_plasteel_cyl.glb — KOTOR II Quarter-Panel Retracting Plasteel Cylinder (`pr_lid_rot_z`!)
#    Vanilla plc_plstccrt: X=[-0.37,0.39], Y=[-0.36,0.39], Z=[0,0.83], front -Y (30 modules!)
#    Opens by sliding a curved vertical ~97-deg quarter-panel sideways (+100 deg around local +Z)
#    cleanly inside the double-walled curved cylinder sleeve, matching `pl_plstcrt_open` (1.833s)!
# ---------------------------------------------------------------------------

def build_env_plasteel_cyl(c: StarWarsMaterialCache) -> list[bpy.types.Object]:
    bm_sb, bm_ds, bm_dk, bm_br, bm_rb, bm_cy, bm_am = (
        bmesh.new(), bmesh.new(), bmesh.new(), bmesh.new(),
        bmesh.new(), bmesh.new(), bmesh.new(),
    )
    lid_ds, lid_dk, lid_br, lid_cy = bmesh.new(), bmesh.new(), bmesh.new(), bmesh.new()

    # Angular geometry (polar XY where -Y front = -90 deg = -pi/2):
    #   Front recessed bay window:  [-137 deg, -43 deg]  (94 deg wide opening centered on -Y)
    #   Fixed double-walled sleeve: [-43 deg, +223 deg]  (266 deg C-shell pocket around sides & back)
    #   Retracting quarter-panel:   [-138.5 deg, -41.5 deg] at t=0 -> [-38.5 deg, +58.5 deg] at +100 deg!
    # Radial clearances (ZERO clipping & ZERO Z-fighting across t in [0..1]):
    #   Inner bay core bulkhead:    r in [0.278, 0.302]  (12 mm inside door)
    #   Sliding quarter-panel door: r in [0.314, 0.336]  (every door detail strictly <= 0.337!)
    #   Outer armored C-shell wall: r in [0.340, 0.368]  (4 mm outside door -> vanishes cleanly into pocket!)
    bay_right = math.radians(-43.0)
    bay_left_hi = math.radians(223.0)   # = -137 deg + 360 deg
    door_start = math.radians(-138.5)
    door_end = math.radians(-41.5)

    # === 1. HEAVY INDUSTRIAL TOP & BOTTOM ARMORED ENDCAPS (Z=0.00..0.106 & Z=0.724..0.834) ===
    bot_prof = [
        (0.352, 0.000), (0.370, 0.026), (0.370, 0.098), (0.358, 0.106),
    ]
    add_lathe(bm_dk, bot_prof, segs=32, cap_bottom=True, cap_top=True)
    add_torus_ring(bm_rb, (0.0, 0.0, 0.024), 0.366, 0.014, major_segs=32, minor_segs=8)
    # Recessed curved lower slide track lip framing the front bay sill
    add_curved_shell_arc(bm_rb, 0.304, 0.338, 0.104, 0.110, math.radians(-139.0), math.radians(-41.0), segs=18)

    top_prof = [
        (0.358, 0.724), (0.370, 0.732), (0.370, 0.782), (0.336, 0.808), (0.282, 0.822),
    ]
    add_lathe(bm_ds, top_prof, segs=32, cap_bottom=True, cap_top=True)
    add_torus_ring(bm_dk, (0.0, 0.0, 0.728), 0.366, 0.014, major_segs=32, minor_segs=8)
    add_torus_ring(bm_br, (0.0, 0.0, 0.782), 0.368, 0.010, major_segs=32, minor_segs=8)
    # Top armored pressure hub & forged brass tie-bar (Z=0.822..0.836)
    add_cylinder(bm_dk, (0.0, 0.0, 0.826), 0.165, 0.155, 0.014, segs=24)
    add_beveled_box(bm_br, (0.0, 0.0, 0.834), (0.24, 0.036, 0.016), bevel=0.004)
    # Front-facing header status bezel above the sliding bay (at -Y, Z=0.758)
    add_beveled_box(bm_dk, (0.0, -0.364, 0.758), (0.14, 0.022, 0.034), bevel=0.004, segs=1)
    add_beveled_box(bm_cy, (0.0, -0.374, 0.758), (0.082, 0.008, 0.014), bevel=0.002, segs=1)

    # === 2. DOUBLE-WALLED CYLINDRICAL POCKET SLEEVE (266-deg C-shell + recessed bay core) ===
    # Outer slate-blue armored C-shell wall (r=0.340..0.368, Z=0.104..0.726)
    add_curved_shell_arc(bm_sb, 0.340, 0.368, 0.104, 0.726, bay_right, bay_left_hi, segs=28, uv_scale=0.9)
    # External horizontal armored clamping bands hugging the fixed 266-deg outer shell (r=0.366..0.376)
    for bz in (0.23, 0.415, 0.60):
        add_curved_shell_arc(bm_dk, 0.366, 0.375, bz - 0.022, bz + 0.022, bay_right, bay_left_hi, segs=28)
    for bz in (0.265, 0.565):
        add_curved_shell_arc(bm_br, 0.367, 0.374, bz - 0.007, bz + 0.007, bay_right, bay_left_hi, segs=28)
    # 5 external molded vertical stiffening ribs around the back/sides (strictly outside front bay!)
    for deg in (0.0, 45.0, 90.0, 135.0, 180.0):
        ang = math.radians(deg)
        ca, sa = math.cos(ang), math.sin(ang)
        add_beveled_box(bm_dk, (ca * 0.368, sa * 0.368, 0.415), (0.026, 0.044, 0.59), bevel=0.005, rot_xyz=(0.0, 0.0, ang))
    # Twin beveled vertical door-jamb armor pillars framing the front bay (strictly r >= 0.340!)
    # Right jamb (-43 deg) leaves r=[0.302..0.340] WIDE OPEN as the real curved wall retraction slot!
    for jamb_deg in (-137.0, -43.0):
        ang = math.radians(jamb_deg)
        ca, sa = math.cos(ang), math.sin(ang)
        add_beveled_box(bm_dk, (ca * 0.359, sa * 0.359, 0.415), (0.034, 0.034, 0.622), bevel=0.005, rot_xyz=(0.0, 0.0, ang))
        add_beveled_box(bm_br, (ca * 0.373, sa * 0.373, 0.415), (0.012, 0.018, 0.52), bevel=0.002, segs=1, rot_xyz=(0.0, 0.0, ang))
    # Rubber vertical doorstop seal strip behind the left jamb (-140 deg) so closed door meets a physical stop
    add_curved_shell_arc(bm_rb, 0.306, 0.338, 0.110, 0.720, math.radians(218.5), math.radians(221.5), segs=2)

    # Inner dark-chassis recessed cylindrical cargo bay bulkhead (r=0.278..0.302, 12mm clear inside door!)
    add_curved_shell_arc(bm_dk, 0.278, 0.302, 0.104, 0.726, bay_right, bay_left_hi, segs=28, uv_scale=0.9)
    # Recessed inner bay floor & ceiling decks (Z=0.106 and Z=0.724)
    add_cylinder(bm_dk, (0.0, 0.0, 0.110), 0.284, 0.284, 0.014, segs=28)
    add_cylinder(bm_dk, (0.0, 0.0, 0.720), 0.284, 0.284, 0.014, segs=28)

    # === 3. INTERIOR SHELVES & AUTHENTIC STAR WARS TECH CARGO (VISIBLE WHEN RETRACTED!) ===
    # Two contoured circular durasteel storage shelves (r=0.272 -> 42 mm clear of sliding door!)
    for sz in (0.310, 0.515):
        add_cylinder(bm_ds, (0.0, 0.0, sz), 0.272, 0.272, 0.018, segs=28)
        add_curved_shell_arc(bm_dk, 0.258, 0.275, sz - 0.011, sz + 0.011, math.radians(-136.0), math.radians(-44.0), segs=14)
    # Vertical interior bay illumination strip along rear interior wall (+Y at y=+0.268)
    add_beveled_box(bm_dk, (0.0, 0.270, 0.415), (0.064, 0.016, 0.52), bevel=0.003, segs=1)
    add_beveled_box(bm_cy, (0.0, 0.261, 0.415), (0.026, 0.008, 0.46), bevel=0.002, segs=1)
    # Bottom compartment (Z=0.117..0.29): horizontal stowed Republic slate/brass supply cylinders
    for cx in (-0.095, 0.095):
        add_cylinder(bm_sb, (cx, 0.03, 0.195), 0.062, 0.062, 0.26, segs=16, rot_xyz=(math.pi * 0.5, 0.0, 0.0))
        add_cylinder(bm_br, (cx, -0.105, 0.195), 0.044, 0.036, 0.028, segs=14, rot_xyz=(math.pi * 0.5, 0.0, 0.0))
    # Middle compartment (Z=0.319..0.50): secured dark-chassis diagnostic cell + amber power indicator
    add_beveled_box(bm_dk, (-0.05, 0.04, 0.395), (0.24, 0.22, 0.145), bevel=0.010)
    add_beveled_box(bm_br, (-0.05, -0.072, 0.405), (0.16, 0.012, 0.034), bevel=0.003, segs=1)
    add_beveled_box(bm_am, (0.04, -0.073, 0.440), (0.036, 0.008, 0.014), bevel=0.002, segs=1)
    add_cylinder(bm_ds, (0.135, 0.02, 0.400), 0.045, 0.045, 0.155, segs=14)
    # Top compartment (Z=0.524..0.70): dual upright pressurized brass/durasteel med-tech canisters
    for cx, cy_c in [(-0.10, -0.02), (0.09, 0.04), (0.01, 0.11)]:
        add_cylinder(bm_ds, (cx, cy_c, 0.600), 0.052, 0.052, 0.145, segs=16)
        add_cylinder(bm_br, (cx, cy_c, 0.680), 0.034, 0.028, 0.024, segs=14)

    # === 4. ARTICULATED RETRACTING CURVED QUARTER-PANEL (`pr_lid_rot_z`, pivot=(0,0,0.415), +100 deg +Z!) ===
    # EVERY part strictly inside r in [0.314, 0.337] -> glides cleanly into the r=[0.302..0.340] pocket!
    add_curved_shell_arc(lid_ds, 0.314, 0.331, 0.114, 0.716, door_start, door_end, segs=20, uv_scale=0.95)
    # Upper & lower dark-chassis curved slide-track guide rails (flush inside r=0.335)
    add_curved_shell_arc(lid_dk, 0.314, 0.335, 0.114, 0.154, door_start, door_end, segs=20)
    add_curved_shell_arc(lid_dk, 0.314, 0.335, 0.676, 0.716, door_start, door_end, segs=20)
    # Mid-height dark recessed horizontal lock channel & leading-edge forged brass slide-grip bar
    add_curved_shell_arc(lid_dk, 0.329, 0.336, 0.388, 0.442, math.radians(-136.0), math.radians(-44.0), segs=18)
    add_curved_shell_arc(lid_br, 0.329, 0.337, 0.275, 0.555, math.radians(-132.5), math.radians(-125.5), segs=4)
    # Subtle glowing cyan biometric seal strip on the curved door (vanishes smoothly into pocket on open!)
    add_curved_shell_arc(lid_cy, 0.331, 0.337, 0.404, 0.426, math.radians(-121.0), math.radians(-109.0), segs=4)

    lid_obj = make_hinged_lid_obj(
        "pr_lid_rot_z",
        [
            (lid_ds, c.get("durasteel"), True),
            (lid_dk, c.get("dark_chassis"), True),
            (lid_br, c.get("aged_brass"), False),
            (lid_cy, c.get("led_cyan"), False),
        ],
        pivot=(0.0, 0.0, 0.415),
        hinge_axis=(0.0, 0.0, 1.0),
        open_deg=100.0,
    )

    return [
        make_mesh_obj("pcyl_sb", bm_sb, c.get("republic_slate"), smooth=True),
        make_mesh_obj("pcyl_ds", bm_ds, c.get("durasteel"), smooth=True),
        make_mesh_obj("pcyl_dk", bm_dk, c.get("dark_chassis"), smooth=False),
        make_mesh_obj("pcyl_br", bm_br, c.get("aged_brass"), smooth=True),
        make_mesh_obj("pcyl_rb", bm_rb, c.get("rubber_trim"), smooth=True),
        make_mesh_obj("pcyl_cy", bm_cy, c.get("led_cyan")),
        make_mesh_obj("pcyl_am", bm_am, c.get("led_amber")),
        lid_obj,
    ]


# ---------------------------------------------------------------------------
# 8. pr_env_metal_crate.glb — Heavy Octagonal Armored Durasteel Cargo Vault (Hinged pr_lid!)
#    Vanilla plc_metalbox: X=[-0.48,0.49], Y=[-0.47,0.51], Z=[0,0.69] (21 modules!)
# ---------------------------------------------------------------------------

def build_env_metal_crate(c: StarWarsMaterialCache) -> list[bpy.types.Object]:
    bm_ds, bm_dk, bm_br, bm_rb, bm_am = bmesh.new(), bmesh.new(), bmesh.new(), bmesh.new(), bmesh.new()
    lid_ds, lid_dk, lid_br, lid_rb = bmesh.new(), bmesh.new(), bmesh.new(), bmesh.new()

    # === BODY (Hollow Octagonal Armored Cargo Vault + Deep Ribbed Steel Cavity) ===
    add_octa_prism(bm_rb, (0.0, 0.0, 0.03), (0.94, 0.94), 0.06, chamfer=0.58, bevel=0.008)
    # Hollow 8-sided armored vault shell (Z=0.05..0.585) with dark interior cargo liner!
    add_hollow_octa(
        bm_ds, bm_dk, (0.0, 0.0, 0.3175), (0.95, 0.95), 0.535,
        chamfer=0.58, wall=0.082, floor_thick=0.085, bevel=0.014, uv_scale=0.85,
    )
    # Recessed interior floor tread ribs & open-center perimeter rubber hatch seal ring (visible when open!)
    for ry in (-0.20, 0.0, 0.20):
        add_beveled_box(bm_rb, (0.0, ry, 0.148), (0.58, 0.042, 0.014), bevel=0.003, segs=1)
    add_hollow_octa(
        bm_rb, None, (0.0, 0.0, 0.581), (0.87, 0.87), 0.014,
        chamfer=0.58, wall=0.042, bevel=0.002, open_bottom=True,
    )
    # 8 forged corner armor bumper ribs stopping cleanly at Z=0.580 (flush below lid!)
    for k in range(8):
        ang = k * math.pi * 0.25 + math.pi * 0.125
        r_rib = 0.482
        add_beveled_box(
            bm_dk, (math.cos(ang) * r_rib, math.sin(ang) * r_rib, 0.318),
            (0.055, 0.062, 0.524), bevel=0.010, rot_xyz=(0.0, 0.0, ang),
        )
    # Cardinal lifting pockets (all 4 sides) + lower clasp mounts on -Y, -X, +X
    for k in range(4):
        ang = k * math.pi * 0.5
        ca, sa = math.cos(ang), math.sin(ang)
        add_beveled_box(bm_dk, (ca * 0.472, sa * 0.472, 0.28), (0.026, 0.30, 0.14), bevel=0.006, rot_xyz=(0.0, 0.0, ang))
        if k != 1:  # leave k=1 (+Y) for dual heavy forged vault barrel hinges!
            add_beveled_box(bm_dk, (ca * 0.478, sa * 0.478, 0.532), (0.026, 0.088, 0.072), bevel=0.004, rot_xyz=(0.0, 0.0, ang))
            add_beveled_box(bm_br, (ca * 0.490, sa * 0.490, 0.532), (0.014, 0.046, 0.052), bevel=0.003, rot_xyz=(0.0, 0.0, ang))
    # Rear (+Y) dual heavy forged vault barrel hinges & brass pins at X=±0.145, Y=+0.472, Z=0.588
    for hx in (-0.145, 0.145):
        add_beveled_box(bm_dk, (hx, 0.468, 0.548), (0.095, 0.036, 0.074), bevel=0.005)
        add_cylinder(bm_br, (hx, 0.472, 0.588), 0.016, 0.016, 0.105, segs=12, rot_xyz=(0.0, math.pi * 0.5, 0.0))
    add_beveled_box(bm_am, (0.0, -0.480, 0.44), (0.075, 0.014, 0.020), bevel=0.003, segs=1)

    # === ANIMATED LID (`pr_lid`, hinged at rear +Y pins (0, +0.472, 0.588), swings -96 deg around +X) ===
    # Stepped octagonal armored hatch cap (Z=0.588..0.676)
    add_octa_prism(lid_dk, (0.0, 0.0, 0.632), (0.92, 0.92), 0.088, chamfer=0.58, bevel=0.015, top_scale=0.92)
    add_octa_prism(lid_ds, (0.0, 0.0, 0.674), (0.64, 0.64), 0.036, chamfer=0.58, bevel=0.008)
    # Detailed armored underside vault-door plug & locking lugs (nests cleanly inside hollow cavity!)
    add_octa_prism(lid_dk, (0.0, 0.0, 0.576), (0.74, 0.74), 0.028, chamfer=0.58, bevel=0.006)
    add_octa_prism(lid_rb, (0.0, 0.0, 0.588), (0.79, 0.79), 0.010, chamfer=0.58, bevel=0.002)
    for ang in (0.0, math.pi * 0.5):
        add_beveled_box(lid_ds, (0.0, 0.0, 0.562), (0.66, 0.044, 0.014), bevel=0.003, rot_xyz=(0.0, 0.0, ang))
    # Top central magnetic lock wheel & brass cross-bar
    add_cylinder(lid_dk, (0.0, 0.0, 0.682), 0.16, 0.14, 0.022, segs=16)
    for ang in (0.0, math.pi * 0.5):
        add_beveled_box(lid_br, (0.0, 0.0, 0.686), (0.28, 0.034, 0.018), bevel=0.004, rot_xyz=(0.0, 0.0, ang))
    # Upper clasp catches on -Y, -X, +X & moving rear hinge arms at X=±0.145, Y=+0.464
    for k in (0, 2, 3):
        ang = k * math.pi * 0.5
        ca, sa = math.cos(ang), math.sin(ang)
        add_beveled_box(lid_dk, (ca * 0.466, sa * 0.466, 0.614), (0.026, 0.088, 0.052), bevel=0.004, rot_xyz=(0.0, 0.0, ang))
        add_beveled_box(lid_br, (ca * 0.478, sa * 0.478, 0.612), (0.014, 0.046, 0.040), bevel=0.003, rot_xyz=(0.0, 0.0, ang))
    for hx in (-0.145, 0.145):
        add_beveled_box(lid_dk, (hx, 0.462, 0.616), (0.058, 0.046, 0.058), bevel=0.005)

    lid_obj = make_hinged_lid_obj(
        "pr_lid",
        [
            (lid_ds, c.get("durasteel"), False),
            (lid_dk, c.get("dark_chassis"), False),
            (lid_br, c.get("aged_brass"), False),
            (lid_rb, c.get("rubber_trim"), False),
        ],
        pivot=(0.0, 0.472, 0.588),
        hinge_axis=(1.0, 0.0, 0.0),
        open_deg=-96.0,
    )

    return [
        make_mesh_obj("mbox_ds", bm_ds, c.get("durasteel")),
        make_mesh_obj("mbox_dk", bm_dk, c.get("dark_chassis")),
        make_mesh_obj("mbox_br", bm_br, c.get("aged_brass")),
        make_mesh_obj("mbox_rb", bm_rb, c.get("rubber_trim")),
        make_mesh_obj("mbox_am", bm_am, c.get("led_amber")),
        lid_obj,
    ]


# ---------------------------------------------------------------------------
# 9. pr_env_fuel_barrel.glb — Heavy Horizontal Pressurized Fuel / Coolant Drum Cradle
#    Vanilla plc_barrel2: X=[-0.63,0.63], Y=[-0.74,0.75], Z=[0,1.42] (158 instances!)
# ---------------------------------------------------------------------------

def build_env_fuel_barrel(c: StarWarsMaterialCache) -> list[bpy.types.Object]:
    bm_oc, bm_ds, bm_dk, bm_br, bm_rb, bm_am = (
        bmesh.new(), bmesh.new(), bmesh.new(), bmesh.new(), bmesh.new(), bmesh.new()
    )

    # Twin heavy chamfered octagonal armored end-cradle bulkheads (Y=-0.66 and Y=+0.66, Z=0.0..1.40)
    for sy in (-0.64, 0.64):
        add_octa_prism(
            bm_dk, (0.0, sy, 0.70), (1.22, 1.38), 0.18,
            chamfer=0.45, bevel=0.018, rot_xyz=(math.pi * 0.5, 0.0, 0.0),
        )
        # Heavy base saddle feet under each bulkhead
        for sx in (-0.42, 0.42):
            add_beveled_box(bm_rb, (sx, sy, 0.03), (0.28, 0.22, 0.06), bevel=0.008, segs=1)
        # Central armored drum endcap boss + recessed pressure hatch
        add_cylinder(bm_ds, (0.0, sy + (0.10 if sy > 0 else -0.10), 0.72), 0.36, 0.32, 0.06, segs=24, rot_xyz=(math.pi * 0.5, 0.0, 0.0))
        add_cylinder(bm_br, (0.0, sy + (0.135 if sy > 0 else -0.135), 0.72), 0.14, 0.14, 0.03, segs=16, rot_xyz=(math.pi * 0.5, 0.0, 0.0))

    # Main 28-segment horizontal ribbed pressure vessel cylinder along Y (center Z=0.72, r=0.55)
    add_cylinder(bm_oc, (0.0, 0.0, 0.72), 0.55, 0.55, 1.18, segs=28, rot_xyz=(math.pi * 0.5, 0.0, 0.0), cyl_uv=True)
    # 3 circumferential steel tension bands around the pressure vessel
    for by in (-0.34, 0.0, 0.34):
        add_torus_ring(bm_ds, (0.0, by, 0.72), 0.556, 0.022, major_segs=28, minor_segs=8, rot_xyz=(math.pi * 0.5, 0.0, 0.0))

    # 4 heavy longitudinal steel guard rails connecting the end cradles (side & upper bumpers)
    for sx, sz in [(-0.58, 0.72), (0.58, 0.72), (-0.44, 1.18), (0.44, 1.18), (-0.44, 0.24), (0.44, 0.24)]:
        add_beveled_box(bm_dk, (sx, 0.0, sz), (0.065, 1.32, 0.075), bevel=0.010)

    # Top brass pressure-relief manifold, transfer valve & status indicator (Z=1.27..1.42)
    add_beveled_box(bm_dk, (0.0, 0.0, 1.30), (0.36, 0.44, 0.09), bevel=0.012)
    add_cylinder(bm_br, (-0.09, -0.08, 1.36), 0.055, 0.055, 0.09, segs=14)
    add_torus_ring(bm_br, (-0.09, -0.08, 1.405), 0.075, 0.012, major_segs=16, minor_segs=6)
    add_cylinder(bm_ds, (0.10, 0.08, 1.365), 0.048, 0.048, 0.08, segs=14)
    add_beveled_box(bm_am, (0.0, -0.225, 1.31), (0.12, 0.016, 0.024), bevel=0.003, segs=1)

    return [
        make_mesh_obj("fbar_oc", bm_oc, c.get("cargo_ochre"), smooth=True),
        make_mesh_obj("fbar_ds", bm_ds, c.get("durasteel"), smooth=True),
        make_mesh_obj("fbar_dk", bm_dk, c.get("dark_chassis")),
        make_mesh_obj("fbar_br", bm_br, c.get("aged_brass"), smooth=True),
        make_mesh_obj("fbar_rb", bm_rb, c.get("rubber_trim")),
        make_mesh_obj("fbar_am", bm_am, c.get("led_amber")),
    ]


# ---------------------------------------------------------------------------
# 10. pr_env_metal_case.glb — Star Wars Brushed-Titanium Field Attache Case (Hinged pr_lid!)
#     Vanilla plc_bag02: X=[-0.23,0.23], Y=[-0.22,0.21], Z=[0,0.09] (28 instances / 9 mods)
# ---------------------------------------------------------------------------

def build_env_metal_case(c: StarWarsMaterialCache) -> list[bpy.types.Object]:
    bm_ds, bm_dk, bm_br, bm_rb = bmesh.new(), bmesh.new(), bmesh.new(), bmesh.new()
    lid_ds, lid_dk, lid_br, lid_rb, lid_cy = (
        bmesh.new(), bmesh.new(), bmesh.new(), bmesh.new(), bmesh.new()
    )

    # Angled naturally at yaw=0.42 rad (~24 deg); front handle on -Y_local, rear hinge along +Y_local!
    yaw = 0.42
    ca, sa = math.cos(yaw), math.sin(yaw)

    def _to_world(lx: float, ly: float, lz: float) -> tuple[float, float, float]:
        return (lx * ca - ly * sa, lx * sa + ly * ca, lz)

    # === BODY (Hollow Lower Brushed-Titanium Tray + Protective Foam-Padded Interior) ===
    add_hollow_box(
        bm_ds, bm_rb, (0.0, 0.0, 0.0225), (0.40, 0.28, 0.045),
        wall=0.020, floor_thick=0.012, bevel=0.006, rot_xyz=(0.0, 0.0, yaw), uv_scale=1.6,
    )
    # Recessed interior foam equipment divider strips inside case cavity
    add_beveled_box(bm_rb, _to_world(-0.04, 0.0, 0.024), (0.016, 0.22, 0.018), bevel=0.002, segs=1, rot_xyz=(0.0, 0.0, yaw))
    add_beveled_box(bm_rb, _to_world(0.08, 0.0, 0.024), (0.14, 0.016, 0.018), bevel=0.002, segs=1, rot_xyz=(0.0, 0.0, yaw))
    # Lower corner bumpers, carry handle (-Y_local), lower brass clasps & rear (+Y_local) miniature hinges
    for sx in (-0.185, 0.185):
        for sy in (-0.125, 0.125):
            add_beveled_box(bm_dk, _to_world(sx, sy, 0.022), (0.042, 0.042, 0.044), bevel=0.005, segs=1, rot_xyz=(0.0, 0.0, yaw))
    add_beveled_box(bm_dk, _to_world(0.0, -0.155, 0.028), (0.12, 0.026, 0.022), bevel=0.004, segs=1, rot_xyz=(0.0, 0.0, yaw))
    for lx in (-0.11, 0.11):
        add_beveled_box(bm_br, _to_world(lx, -0.144, 0.030), (0.032, 0.016, 0.024), bevel=0.002, segs=1, rot_xyz=(0.0, 0.0, yaw))
        # Twin rear barrel hinges along +Y_local (y=+0.142, z=0.046)
        add_beveled_box(bm_dk, _to_world(lx, 0.140, 0.034), (0.036, 0.014, 0.020), bevel=0.002, segs=1, rot_xyz=(0.0, 0.0, yaw))
        add_cylinder(
            bm_br, _to_world(lx, 0.143, 0.046), 0.007, 0.007, 0.038, segs=10,
            rot_xyz=(0.0, math.pi * 0.5, yaw),
        )

    # === ANIMATED LID (`pr_lid`, hinged along rotated rear spine +Y_local, axis [cos(yaw), sin(yaw), 0]) ===
    # Compose Rz(yaw) @ Rx(pi) so hollow upper clamshell faces -Z cleanly along yaw!
    from mathutils import Euler
    lid_rot = tuple((Euler((0.0, 0.0, yaw), "XYZ").to_matrix() @ Euler((math.pi, 0.0, 0.0), "XYZ").to_matrix()).to_euler("XYZ"))
    add_hollow_box(
        lid_ds, lid_rb, (0.0, 0.0, 0.066), (0.40, 0.28, 0.040),
        wall=0.020, floor_thick=0.012, bevel=0.006, rot_xyz=lid_rot, uv_scale=1.6,
    )
    # Top stiffening ribs, upper corner bumpers, front clasps & cyan status pip
    for rx in (-0.11, 0.0, 0.11):
        add_beveled_box(lid_dk, _to_world(rx, 0.0, 0.088), (0.032, 0.22, 0.009), bevel=0.002, segs=1, rot_xyz=(0.0, 0.0, yaw))
    for sx in (-0.185, 0.185):
        for sy in (-0.125, 0.125):
            add_beveled_box(lid_dk, _to_world(sx, sy, 0.066), (0.042, 0.042, 0.040), bevel=0.005, segs=1, rot_xyz=(0.0, 0.0, yaw))
    for lx in (-0.11, 0.11):
        add_beveled_box(lid_br, _to_world(lx, -0.144, 0.058), (0.032, 0.016, 0.022), bevel=0.002, segs=1, rot_xyz=(0.0, 0.0, yaw))
        add_beveled_box(lid_dk, _to_world(lx, 0.140, 0.056), (0.024, 0.016, 0.020), bevel=0.002, segs=1, rot_xyz=(0.0, 0.0, yaw))
    add_beveled_box(lid_cy, _to_world(0.0, -0.145, 0.068), (0.030, 0.008, 0.008), bevel=0.001, segs=1, rot_xyz=(0.0, 0.0, yaw))

    lid_obj = make_hinged_lid_obj(
        "pr_lid",
        [
            (lid_ds, c.get("durasteel"), False),
            (lid_dk, c.get("dark_chassis"), False),
            (lid_br, c.get("aged_brass"), False),
            (lid_rb, c.get("rubber_trim"), False),
            (lid_cy, c.get("led_cyan"), False),
        ],
        pivot=_to_world(0.0, 0.143, 0.046),
        hinge_axis=(ca, sa, 0.0),
        open_deg=-102.0,
    )

    return [
        make_mesh_obj("mcase_ds", bm_ds, c.get("durasteel")),
        make_mesh_obj("mcase_dk", bm_dk, c.get("dark_chassis")),
        make_mesh_obj("mcase_br", bm_br, c.get("aged_brass")),
        make_mesh_obj("mcase_rb", bm_rb, c.get("rubber_trim")),
        lid_obj,
    ]


PACK_1_BUILDERS = [
    ("pr_env_comp_pnl", build_env_comp_pnl, 0.0),
    ("pr_env_crate", build_env_crate, 0.0),
    ("pr_env_locker", build_env_locker, 0.0),
    ("pr_env_kolto", build_env_kolto, 0.0),
    ("pr_env_kolto_tank", build_env_kolto_tank, 0.0),
    ("pr_env_cantina_tbl", build_env_cantina_tbl, 0.0),
    ("pr_env_workbench", build_env_workbench, 0.0),
    ("pr_env_lab_station", build_env_lab_station, 0.0),
    ("pr_env_plasteel_cyl", build_env_plasteel_cyl, 0.0),
    ("pr_env_metal_crate", build_env_metal_crate, 0.0),
    ("pr_env_fuel_barrel", build_env_fuel_barrel, 0.0),
    ("pr_env_metal_case", build_env_metal_case, 0.0),
]


def main() -> int:
    argv = sys.argv[sys.argv.index("--") + 1 :] if "--" in sys.argv else []
    ap = argparse.ArgumentParser(description="Build Project Redemption Clean-Room 3951 BBY pr_env_*.glb Assets")
    ap.add_argument("--pack-dir", type=Path, default=Path(__file__).resolve().parents[2] / "pack")
    ap.add_argument("--pack", choices=("1", "2", "3", "all"), default="all")
    ap.add_argument("--only", type=str, default="", help="Comma-separated stem filter (e.g. pr_env_comp_pnl,pr_env_kolto)")
    args = ap.parse_args(argv)

    models_dir = (args.pack_dir.resolve() / "models")
    filter_stems = {s.strip() for s in args.only.split(",") if s.strip()} if args.only else None

    builders = []
    if args.pack in ("1", "all"):
        builders.extend(PACK_1_BUILDERS)
    if args.pack in ("2", "all"):
        from build_env_furniture_tech import PACK_2_BUILDERS
        builders.extend(PACK_2_BUILDERS)
    if args.pack in ("3", "all"):
        from build_env_tombs_props import PACK_3_BUILDERS
        builders.extend(PACK_3_BUILDERS)

    with tempfile.TemporaryDirectory(prefix="pr_env_pbr_") as td:
        cache = StarWarsMaterialCache(Path(td))
        run_prop_batch(builders, models_dir, cache, filter_stems=filter_stems)
    return 0


if __name__ == "__main__":
    raise SystemExit(main())
