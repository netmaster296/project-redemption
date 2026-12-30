#!/usr/bin/env python3
"""
Project Redemption — Pack 2: Station, Ship & Office Furniture, Consoles & Storage (`pr_env_*.glb`)
(Blender 4.5 + NumPy, 100% Clean-Room 3951 BBY Star Wars PBR, `extras.odyssey_z_up = true`)

11 High-Impact Props:
 11. pr_env_locker_tall.glb    (plc_lockerlg)                    0.35 x 0.44 x 1.95 m, front -X
 12. pr_env_nil_locker.glb     (plc_nil_locker)                  0.84 x 1.10 x 2.00 m, front -X
 13. pr_env_chair_exec.glb     (plc_chair2)                      0.49 x 0.56 x 0.99 m, faces -X
 14. pr_env_chair_cantina.glb  (plc_chair4)                      0.68 x 0.82 x 1.15 m, faces +Y
 15. pr_env_office_desk.glb    (plc_desk1)                       3.18 x 0.85 x 0.71 m, front -Y
 16. pr_env_ex_desk.glb        (plc_exdesk)                      2.22 x 1.23 x 1.20 m, open +Y
 17. pr_env_file_cabinet.glb   (plc_filecab)                     0.60 x 0.70 x 1.28 m, front +Y
 18. pr_env_info_terminal.glb  (plc_infoterm, plc_infoterm_b)    0.79 x 0.48 x 1.55 m, front -Y
 19. pr_env_comm_panel.glb     (plc_commpanel)                   1.65 x 0.78 x 1.80 m, front -Y
 20. pr_env_pwr_conduit.glb    (plc_pwrcond)                     1.26 x 0.25 x 0.77 m
 21. pr_env_shelf_rack.glb     (plc_shelf001/02/03/04)           3.48 x 1.16 x 2.52 m
"""

from __future__ import annotations

import math
import sys
from pathlib import Path

import bmesh
import bpy

_ASSETS_DIR = str(Path(__file__).resolve().parent)
if _ASSETS_DIR not in sys.path:
    sys.path.insert(0, _ASSETS_DIR)

from build_env_pbr_lib import (  # noqa: E402
    StarWarsMaterialCache,
    add_beveled_box,
    add_cushion_box,
    add_cylinder,
    add_hollow_box,
    add_lathe,
    add_louver_vent,
    add_octa_prism,
    add_quad_panel,
    add_swept_polyline,
    add_tapered_box,
    add_torus_ring,
    add_tube_between,
    make_hinged_lid_obj,
    make_mesh_obj,
)


# ---------------------------------------------------------------------------
# 11. pr_env_locker_tall.glb — Slim Vertical Republic / Station Wall Locker (Hinged pr_lid!)
#     Vanilla plc_lockerlg: X=[-0.18,0.17], Y=[-0.21,0.24], Z=[0,1.95], front -X
# ---------------------------------------------------------------------------

def build_env_locker_tall(c: StarWarsMaterialCache) -> list[bpy.types.Object]:
    bm_sb, bm_ds, bm_dk, bm_br = bmesh.new(), bmesh.new(), bmesh.new(), bmesh.new()
    lid_ds, lid_dk, lid_br, lid_cy = bmesh.new(), bmesh.new(), bmesh.new(), bmesh.new()

    # === BODY (Hollow Front-Opening Vertical Wall Locker + 3 Interior Steel Shelves) ===
    add_beveled_box(bm_dk, (0.0, 0.01, 0.05), (0.33, 0.43, 0.10), bevel=0.008)
    # Ry(-pi/2) maps local +Z (open face) -> world -X, local X -> world +Z, local Y -> world +Y!
    add_hollow_box(
        bm_sb, bm_dk, (0.0, 0.01, 0.99), (1.80, 0.43, 0.33),
        wall=0.032, floor_thick=0.036, bevel=0.010, rot_xyz=(0.0, -math.pi * 0.5, 0.0), uv_scale=0.65,
    )
    # 3 interior horizontal durasteel gear shelves & rear coat bar inside locker cavity!
    for sz in (0.56, 1.02, 1.48):
        add_beveled_box(bm_ds, (0.008, 0.01, sz), (0.25, 0.345, 0.022), bevel=0.004, segs=1)
    # Stepped beveled top ventilation crown (Z=1.88..1.95)
    add_tapered_box(bm_dk, (0.0, 0.01, 1.915), (0.34, 0.44), (0.28, 0.38), 0.07, bevel=0.010)
    # Side & rear structural seam bands (stopping behind front face X=-0.155 so they never cross the opening!)
    for rz in (0.58, 1.38):
        for sy in (-0.210, 0.230):
            add_beveled_box(bm_dk, (0.015, sy, rz), (0.30, 0.020, 0.032), bevel=0.004)
        add_beveled_box(bm_dk, (0.168, 0.01, rz), (0.020, 0.442, 0.032), bevel=0.004)
    # 3 fixed barrel hinge mounts & brass pins on +Y edge of front face at (-0.168, +0.205, hz)
    for hz in (0.35, 1.00, 1.65):
        add_beveled_box(bm_dk, (-0.156, 0.214, hz), (0.028, 0.026, 0.088), bevel=0.003)
        add_cylinder(bm_br, (-0.168, 0.205, hz), 0.011, 0.011, 0.092, segs=10)

    # === ANIMATED DOOR (`pr_lid`, hinged at (-0.168, +0.205, 0.99), swings -105 deg around +Z -> OUTWARD -X!) ===
    add_beveled_box(lid_ds, (-0.168, 0.01, 0.99), (0.024, 0.365, 1.72), bevel=0.008)
    # Upper & lower cooling louver vents on door facing -X
    add_louver_vent(lid_dk, lid_ds, (-0.177, 0.01, 1.56), 0.24, 0.24, depth=0.016, n_slats=5, rot_xyz=(0.0, 0.0, -math.pi * 0.5))
    add_louver_vent(lid_dk, lid_ds, (-0.177, 0.01, 0.34), 0.24, 0.20, depth=0.016, n_slats=4, rot_xyz=(0.0, 0.0, -math.pi * 0.5))
    # Recessed lock keypad, brass pull handle, cyan indicator & inner door stiffening rail
    add_beveled_box(lid_dk, (-0.176, -0.10, 1.02), (0.018, 0.075, 0.22), bevel=0.004)
    add_cylinder(lid_br, (-0.184, -0.10, 1.00), 0.010, 0.010, 0.14, segs=10)
    add_beveled_box(lid_cy, (-0.182, -0.10, 1.10), (0.008, 0.036, 0.014), bevel=0.002, segs=1)
    add_beveled_box(lid_dk, (-0.156, 0.01, 0.99), (0.012, 0.28, 1.58), bevel=0.003, segs=1)
    for hz in (0.35, 1.00, 1.65):
        add_beveled_box(lid_dk, (-0.168, 0.196, hz), (0.022, 0.028, 0.056), bevel=0.003)

    lid_obj = make_hinged_lid_obj(
        "pr_lid",
        [
            (lid_ds, c.get("durasteel"), False),
            (lid_dk, c.get("dark_chassis"), False),
            (lid_br, c.get("aged_brass"), False),
            (lid_cy, c.get("led_cyan"), False),
        ],
        pivot=(-0.168, 0.205, 0.99),
        hinge_axis=(0.0, 0.0, 1.0),
        open_deg=-105.0,
    )

    return [
        make_mesh_obj("ltall_sb", bm_sb, c.get("republic_slate")),
        make_mesh_obj("ltall_ds", bm_ds, c.get("durasteel")),
        make_mesh_obj("ltall_dk", bm_dk, c.get("dark_chassis")),
        make_mesh_obj("ltall_br", bm_br, c.get("aged_brass")),
        lid_obj,
    ]


# ---------------------------------------------------------------------------
# 12. pr_env_nil_locker.glb — Ravager Sith Warship Bulkhead Armor Locker (Hinged pr_lid!)
#     Vanilla plc_nil_locker: X=[-0.18,+0.66], Y=[-0.54,+0.57], Z=[0,2.00], front -X
# ---------------------------------------------------------------------------

def build_env_nil_locker(c: StarWarsMaterialCache) -> list[bpy.types.Object]:
    bm_dk, bm_ds, bm_br, bm_cr = bmesh.new(), bmesh.new(), bmesh.new(), bmesh.new()
    lid_dk, lid_ds, lid_br, lid_cr = bmesh.new(), bmesh.new(), bmesh.new(), bmesh.new()

    # === BODY (Swept-Back Sith Warship Bulkhead with True Recessed Armored Interior Bay!) ===
    # Rear sloped armored bulkhead wedge behind the interior locker bay (X=+0.12..+0.64)
    add_tapered_box(
        bm_dk, (0.36, 0.01, 1.00),
        (0.56, 1.06), (0.28, 0.84), 2.00,
        bevel=0.018, top_offset_xy=(-0.14, 0.0), uv_scale=0.55,
    )
    # Heavy bolted vertical flanking armor buttress pillars framing the open central bay (Y=±0.40)
    for sy_sign in (-1.0, 1.0):
        add_tapered_box(
            bm_ds, (0.10, 0.01 + sy_sign * 0.41, 0.98),
            (0.54, 0.22), (0.30, 0.16), 1.96,
            bevel=0.014, top_offset_xy=(-0.12, 0.0),
        )
    # Top & bottom front armored bay threshold lintels (Z=0.0..0.11 and Z=1.89..2.00)
    add_beveled_box(bm_dk, (-0.01, 0.01, 0.055), (0.34, 0.70, 0.11), bevel=0.010)
    add_beveled_box(bm_dk, (-0.01, 0.01, 1.945), (0.34, 0.70, 0.11), bevel=0.010)
    # Recessed dark interior bay shell (X=-0.15..+0.15, Y=-0.29..+0.31, Z=0.11..1.89)
    add_hollow_box(
        bm_dk, None, (0.0, 0.01, 1.00), (1.78, 0.62, 0.30),
        wall=0.026, floor_thick=0.032, bevel=0.005, rot_xyz=(0.0, -math.pi * 0.5, 0.0), uv_scale=0.65,
    )
    # Interior Sith warship equipment shelves, rear slotted weapon rack & overhead crimson bay strip!
    for sz in (0.66, 1.28):
        add_beveled_box(bm_ds, (0.005, 0.01, sz), (0.24, 0.54, 0.028), bevel=0.005)
    for ry in (-0.16, 0.01, 0.18):
        add_beveled_box(bm_ds, (0.115, ry, 1.00), (0.018, 0.036, 1.66), bevel=0.003)
    add_beveled_box(bm_cr, (-0.04, 0.01, 1.855), (0.024, 0.36, 0.014), bevel=0.002, segs=1)
    # 3 heavy forged vertical Sith barrel hinges along +Y edge of door at (-0.172, +0.318, hz)
    for hz in (0.38, 1.00, 1.62):
        add_beveled_box(bm_dk, (-0.156, 0.326, hz), (0.036, 0.034, 0.105), bevel=0.004)
        add_cylinder(bm_br, (-0.172, 0.318, hz), 0.014, 0.014, 0.112, segs=12)

    # === ANIMATED BLAST DOOR (`pr_lid`, hinged at (-0.172, +0.318, 1.00), swings -105 deg around +Z -> OUTWARD -X!) ===
    add_beveled_box(lid_ds, (-0.162, 0.01, 1.00), (0.042, 0.615, 1.78), bevel=0.010)
    add_beveled_box(lid_dk, (-0.178, 0.01, 1.00), (0.020, 0.44, 1.62), bevel=0.008)
    # Inner blast-door locking bolt bars (visible on reverse side when door swings open!)
    add_beveled_box(lid_dk, (-0.140, 0.01, 1.00), (0.016, 0.48, 1.62), bevel=0.005)
    for lz in (0.52, 1.00, 1.48):
        add_beveled_box(lid_ds, (-0.182, 0.01, lz), (0.020, 0.56, 0.065), bevel=0.006)
        add_beveled_box(lid_br, (-0.132, 0.01, lz), (0.012, 0.44, 0.032), bevel=0.003)
    # Vertical manual override lock bar + subtle crimson Sith warship security indicator
    add_cylinder(lid_br, (-0.188, -0.16, 1.00), 0.014, 0.014, 0.34, segs=12)
    add_beveled_box(lid_cr, (-0.188, 0.14, 1.18), (0.010, 0.055, 0.022), bevel=0.002, segs=1)
    for hz in (0.38, 1.00, 1.62):
        add_beveled_box(lid_dk, (-0.170, 0.304, hz), (0.030, 0.034, 0.068), bevel=0.004)

    lid_obj = make_hinged_lid_obj(
        "pr_lid",
        [
            (lid_dk, c.get("dark_chassis"), False),
            (lid_ds, c.get("durasteel"), False),
            (lid_br, c.get("aged_brass"), False),
            (lid_cr, c.get("led_crimson"), False),
        ],
        pivot=(-0.172, 0.318, 1.00),
        hinge_axis=(0.0, 0.0, 1.0),
        open_deg=-105.0,
    )

    return [
        make_mesh_obj("nillkr_dk", bm_dk, c.get("dark_chassis")),
        make_mesh_obj("nillkr_ds", bm_ds, c.get("durasteel")),
        make_mesh_obj("nillkr_br", bm_br, c.get("aged_brass")),
        make_mesh_obj("nillkr_cr", bm_cr, c.get("led_crimson")),
        lid_obj,
    ]


# ---------------------------------------------------------------------------
# 13. pr_env_chair_exec.glb — Old Republic Cantilevered Executive / Station Chair
#     Vanilla plc_chair2: X=[-0.28,0.22], Y=[-0.28,0.28], Z=[0,0.99], faces -X (backrest at +X)
# ---------------------------------------------------------------------------

def build_env_chair_exec(c: StarWarsMaterialCache) -> list[bpy.types.Object]:
    bm_ds, bm_dk, bm_lth, bm_br = bmesh.new(), bmesh.new(), bmesh.new(), bmesh.new()

    # Swept cantilevered twin brushed-durasteel S-frame rails (left & right at Y=±0.21)
    # Matches exact vanilla profile on Sheet 2 row 4: floor runner X=+0.18..-0.22, rises diagonally to front seat X=-0.22 Z=0.42, runs back to X=+0.17 Z=0.45, rises to headrest X=+0.19 Z=0.94!
    for sy in (-0.20, 0.20):
        rail_pts = [
            (0.18, sy, 0.025),
            (-0.18, sy, 0.025),
            (-0.22, sy, 0.07),
            (-0.12, sy, 0.24),
            (-0.22, sy, 0.42),
            (0.12, sy, 0.44),
            (0.18, sy, 0.50),
            (0.19, sy, 0.92),
        ]
        add_swept_polyline(bm_ds, rail_pts, 0.036, 0.032, up_hint=(0.0, 1.0, 0.0))
    # Cross-stabilizer bars at floor, under seat, and upper back
    add_beveled_box(bm_dk, (0.02, 0.0, 0.025), (0.34, 0.44, 0.028), bevel=0.006)
    add_beveled_box(bm_dk, (-0.04, 0.0, 0.405), (0.36, 0.44, 0.032), bevel=0.008)
    add_beveled_box(bm_ds, (0.195, 0.0, 0.72), (0.032, 0.42, 0.055), bevel=0.008)

    # Ergonomic sculpted dark synth-leather seat cushion (Z=0.42..0.49, facing -X, flat holding-edge loops!)
    add_cushion_box(bm_lth, (-0.04, 0.0, 0.455), (0.42, 0.48, 0.072), bevel=0.018, segs=3)
    # Contoured lower lumbar + upper backrest + sculpted headrest pads (at X=+0.155)
    add_cushion_box(bm_lth, (0.145, 0.0, 0.62), (0.072, 0.44, 0.22), bevel=0.016, segs=3, rot_xyz=(0.0, -0.08, 0.0))
    add_cushion_box(bm_lth, (0.160, 0.0, 0.86), (0.068, 0.40, 0.21), bevel=0.016, segs=3, rot_xyz=(0.0, -0.04, 0.0))
    # Subtle brass trim accents on side pivot caps
    for sy in (-0.225, 0.225):
        add_cylinder(bm_br, (0.16, sy, 0.46), 0.022, 0.022, 0.016, segs=12, rot_xyz=(math.pi * 0.5, 0.0, 0.0))

    return [
        make_mesh_obj("ch2_ds", bm_ds, c.get("durasteel")),
        make_mesh_obj("ch2_dk", bm_dk, c.get("dark_chassis")),
        make_mesh_obj("ch2_lth", bm_lth, c.get("dark_leather"), smooth=True),
        make_mesh_obj("ch2_br", bm_br, c.get("aged_brass"), smooth=True),
    ]


# ---------------------------------------------------------------------------
# 14. pr_env_chair_cantina.glb — Old Republic Pedestal Swivel Lounge Chair
#     Vanilla plc_chair4: X=[-0.34,0.34], Y=[-0.51,0.32], Z=[0,1.16], faces +Y (backrest at -Y)
# ---------------------------------------------------------------------------

def build_env_chair_cantina(c: StarWarsMaterialCache) -> list[bpy.types.Object]:
    bm_ds, bm_dk, bm_lth, bm_br = bmesh.new(), bmesh.new(), bmesh.new(), bmesh.new()

    # Weighted 24-segment beveled pedestal base & ribbed swivel column (Z=0.0..0.44)
    base_prof = [(0.26, 0.00), (0.26, 0.035), (0.20, 0.075), (0.08, 0.11), (0.068, 0.40), (0.11, 0.44)]
    add_lathe(bm_dk, base_prof, segs=24, center=(0.0, -0.06, 0.0))
    add_torus_ring(bm_br, (0.0, -0.06, 0.115), 0.078, 0.011, major_segs=20, minor_segs=8)

    # Molded Star Wars curved durasteel under-seat shell & tapered outer back shell
    add_tapered_box(bm_ds, (0.0, -0.02, 0.445), (0.48, 0.54), (0.64, 0.62), 0.085, bevel=0.020)
    add_tapered_box(
        bm_ds, (0.0, -0.365, 0.80),
        (0.62, 0.11), (0.42, 0.09), 0.68,
        bevel=0.022, rot_xyz=(-0.22, 0.0, 0.0),
    )
    # Sculpted side armrest bolsters curving cleanly along +/-X
    for sx in (-0.30, 0.30):
        add_beveled_box(bm_ds, (sx, -0.08, 0.56), (0.072, 0.52, 0.16), bevel=0.020, segs=2)

    # Deep upholstered dark synth-leather seat cushion & segmented winged backrest (facing +Y, zero ballooning!)
    add_cushion_box(bm_lth, (0.0, 0.01, 0.505), (0.52, 0.56, 0.085), bevel=0.020, segs=3)
    add_cushion_box(bm_lth, (0.0, -0.305, 0.72), (0.50, 0.085, 0.34), bevel=0.018, segs=3, rot_xyz=(-0.22, 0.0, 0.0))
    add_cushion_box(bm_lth, (0.0, -0.365, 1.01), (0.38, 0.080, 0.24), bevel=0.018, segs=3, rot_xyz=(-0.18, 0.0, 0.0))
    # Subtle brass trim spine on rear shell
    add_beveled_box(bm_br, (0.0, -0.425, 0.78), (0.06, 0.024, 0.52), bevel=0.006, rot_xyz=(-0.22, 0.0, 0.0))

    return [
        make_mesh_obj("ch4_ds", bm_ds, c.get("durasteel"), smooth=False),
        make_mesh_obj("ch4_dk", bm_dk, c.get("dark_chassis"), smooth=True),
        make_mesh_obj("ch4_lth", bm_lth, c.get("dark_leather"), smooth=True),
        make_mesh_obj("ch4_br", bm_br, c.get("aged_brass"), smooth=True),
    ]


# ---------------------------------------------------------------------------
# 15. pr_env_office_desk.glb — Arched Citadel Station / Republic Office Desk
#     Vanilla plc_desk1: X=[-1.60,1.60], Y=[-0.39,0.47], Z=[0,0.71]
# ---------------------------------------------------------------------------

def build_env_office_desk(c: StarWarsMaterialCache) -> list[bpy.types.Object]:
    bm_ds, bm_dk, bm_br, bm_rb, bm_scr = bmesh.new(), bmesh.new(), bmesh.new(), bmesh.new(), bmesh.new()

    # Sweeping curved Old Republic architectural end-piers (exact arched silhouette of plc_desk1!)
    for sign in (-1.0, 1.0):
        pier_pts = [
            (sign * 1.54, 0.04, 0.02),
            (sign * 1.54, 0.04, 0.24),
            (sign * 1.48, 0.04, 0.48),
            (sign * 1.32, 0.04, 0.63),
            (sign * 1.12, 0.04, 0.67),
        ]
        add_swept_polyline(bm_dk, pier_pts, 0.14, 0.78, up_hint=(0.0, 1.0, 0.0))
        add_beveled_box(bm_ds, (sign * 1.42, 0.04, 0.30), (0.18, 0.72, 0.52), bevel=0.018)
        # Brass accent inlay along outer pier curve
        add_beveled_box(bm_br, (sign * 1.59, 0.04, 0.30), (0.018, 0.56, 0.045), bevel=0.004)
        add_beveled_box(bm_rb, (sign * 1.48, 0.04, 0.015), (0.22, 0.80, 0.03), bevel=0.005, segs=1)

    # Wide sleek beveled durasteel desktop (Z=0.64..0.71, X=[-1.36,+1.36], Y=[-0.38,+0.46])
    add_beveled_box(bm_ds, (0.0, 0.04, 0.675), (2.68, 0.84, 0.070), bevel=0.014)
    # Recessed dark structural modesty panel & longitudinal cable trough underneath
    add_beveled_box(bm_dk, (0.0, -0.24, 0.44), (2.48, 0.075, 0.38), bevel=0.012)
    add_beveled_box(bm_br, (0.0, -0.282, 0.48), (2.20, 0.018, 0.032), bevel=0.004)
    # Flush built-in dark blotter mat & recessed Aurebesh desktop terminal slate (matching vanilla Mesh16/32)
    add_beveled_box(bm_rb, (0.0, 0.08, 0.711), (1.10, 0.48, 0.008), bevel=0.002, segs=1)
    add_beveled_box(bm_dk, (-0.22, -0.14, 0.713), (0.74, 0.34, 0.012), bevel=0.004, segs=1)
    add_quad_panel(bm_scr, (-0.22, -0.14, 0.720), 0.66, 0.28, rot_xyz=(-math.pi * 0.5, 0.0, 0.0))

    return [
        make_mesh_obj("dsk1_ds", bm_ds, c.get("durasteel")),
        make_mesh_obj("dsk1_dk", bm_dk, c.get("dark_chassis")),
        make_mesh_obj("dsk1_br", bm_br, c.get("aged_brass")),
        make_mesh_obj("dsk1_rb", bm_rb, c.get("rubber_trim")),
        make_mesh_obj("dsk1_scr", bm_scr, c.get("comp_screen")),
    ]


# ---------------------------------------------------------------------------
# 16. pr_env_ex_desk.glb — Executive Czerka / Republic Wraparound Command Desk
#     Vanilla plc_exdesk: X=[-1.14,1.09], Y=[-0.66,0.58], Z=[0,1.20], open +Y, monitor at +X,-Y
# ---------------------------------------------------------------------------

def build_env_ex_desk(c: StarWarsMaterialCache) -> list[bpy.types.Object]:
    bm_ds, bm_dk, bm_br, bm_lth, bm_scr, bm_cy = (
        bmesh.new(), bmesh.new(), bmesh.new(), bmesh.new(), bmesh.new(), bmesh.new()
    )

    # Faceted wraparound front privacy hull (along -Y, tapered sleek Star Wars executive base)
    add_tapered_box(bm_dk, (-0.02, -0.44, 0.41), (2.14, 0.42), (2.20, 0.36), 0.82, bevel=0.020)
    add_beveled_box(bm_ds, (-0.02, -0.625, 0.48), (1.92, 0.05, 0.54), bevel=0.014)
    add_beveled_box(bm_br, (-0.02, -0.652, 0.64), (1.80, 0.022, 0.042), bevel=0.004)

    # Left & right wraparound drawer wings extending toward +Y (leaving wide open knee well at +Y!)
    for sx in (-0.88, 0.84):
        add_beveled_box(bm_dk, (sx, 0.04, 0.39), (0.46, 1.04, 0.78), bevel=0.018)
        add_beveled_box(bm_ds, (sx, 0.562, 0.39), (0.38, 0.024, 0.62), bevel=0.008)
        # Drawer pulls on inner/rear face (+Y)
        for dz in (0.24, 0.52):
            add_beveled_box(bm_br, (sx, 0.576, dz), (0.18, 0.018, 0.024), bevel=0.004)

    # Executive desktop surface (Z=0.76..0.82) with inlaid dark leather pad
    add_beveled_box(bm_ds, (-0.02, -0.06, 0.79), (2.20, 1.18, 0.065), bevel=0.014)
    add_beveled_box(bm_lth, (-0.04, 0.04, 0.824), (1.28, 0.62, 0.012), bevel=0.004, segs=1)
    # Raised outer privacy cowling along -Y edge (Z=0.82..0.94)
    add_beveled_box(bm_dk, (-0.02, -0.58, 0.88), (2.16, 0.12, 0.13), bevel=0.014)

    # Corner executive hooded holo-monitor at +X, -Y (exact parallel screen alignment inside bezel!)
    from mathutils import Euler, Matrix, Vector
    add_beveled_box(bm_dk, (0.68, -0.34, 0.88), (0.24, 0.18, 0.12), bevel=0.012)
    mon_ctr = Vector((0.68, -0.32, 1.05))
    mon_rot = Euler((0.22, 0.0, -0.28), "XYZ")
    add_beveled_box(bm_ds, tuple(mon_ctr), (0.54, 0.11, 0.30), bevel=0.014, rot_xyz=tuple(mon_rot))
    # Screen faces local +Y inside monitor frame -> compose mon_rot @ Rz(pi)
    scr_rot = (mon_rot.to_matrix() @ Euler((0.0, 0.0, math.pi), "XYZ").to_matrix()).to_euler("XYZ")
    scr_ctr = mon_ctr + (mon_rot.to_matrix() @ Vector((0.0, 0.058, 0.0)))
    add_quad_panel(bm_scr, tuple(scr_ctr), 0.45, 0.22, rot_xyz=tuple(scr_rot))
    add_beveled_box(bm_cy, (-0.02, -0.654, 0.88), (0.34, 0.012, 0.016), bevel=0.002, segs=1)

    return [
        make_mesh_obj("exd_ds", bm_ds, c.get("durasteel")),
        make_mesh_obj("exd_dk", bm_dk, c.get("dark_chassis")),
        make_mesh_obj("exd_br", bm_br, c.get("aged_brass")),
        make_mesh_obj("exd_lth", bm_lth, c.get("dark_leather")),
        make_mesh_obj("exd_scr", bm_scr, c.get("comm_screen")),
        make_mesh_obj("exd_cy", bm_cy, c.get("led_cyan")),
    ]


# ---------------------------------------------------------------------------
# 17. pr_env_file_cabinet.glb — Chamfered Armored Datavault Filing Cabinet
#     Vanilla plc_filecab: X=[-0.30,0.30], Y=[-0.41,0.30], Z=[0,1.28], front +Y
# ---------------------------------------------------------------------------

def build_env_file_cabinet(c: StarWarsMaterialCache) -> list[bpy.types.Object]:
    bm_ds, bm_dk, bm_sb, bm_br, bm_cy = bmesh.new(), bmesh.new(), bmesh.new(), bmesh.new(), bmesh.new()

    # Chamfered octagonal Star Wars cabinet housing (X=[-0.30,+0.30], Y=[-0.40,+0.26], Z=0.0..1.28)
    add_beveled_box(bm_dk, (0.0, -0.07, 0.045), (0.58, 0.64, 0.09), bevel=0.010)
    add_octa_prism(
        bm_sb, (0.0, -0.07, 0.66), (0.59, 1.18), 0.64,
        chamfer=0.22, bevel=0.014, rot_xyz=(math.pi * 0.5, 0.0, 0.0), uv_scale=0.8,
    )
    # Armored side reinforcement trim
    for sx in (-0.296, 0.296):
        add_beveled_box(bm_dk, (sx, -0.07, 0.66), (0.018, 0.48, 0.96), bevel=0.005)
    # Top data-tray rim lip
    add_beveled_box(bm_dk, (0.0, -0.07, 1.262), (0.48, 0.56, 0.036), bevel=0.008)

    # Twin deep recessed armored security drawers facing +Y (matching exact vanilla Sheet 4 row 4!)
    for dz in (0.38, 0.92):
        add_beveled_box(bm_dk, (0.0, 0.255, dz), (0.48, 0.035, 0.44), bevel=0.008)
        add_beveled_box(bm_ds, (0.0, 0.272, dz), (0.42, 0.028, 0.38), bevel=0.008)
        # Sculpted horizontal steel pull-handle protruding cleanly to Y=+0.30
        add_beveled_box(bm_br, (0.0, 0.292, dz + 0.09), (0.24, 0.024, 0.034), bevel=0.005)
        add_beveled_box(bm_dk, (0.0, 0.285, dz - 0.05), (0.18, 0.014, 0.055), bevel=0.003)
    # Central security lock bar & subtle cyan biometric status indicator
    add_beveled_box(bm_dk, (0.0, 0.270, 0.65), (0.46, 0.024, 0.06), bevel=0.005)
    add_beveled_box(bm_cy, (0.14, 0.284, 0.65), (0.05, 0.010, 0.016), bevel=0.002, segs=1)

    return [
        make_mesh_obj("fcab_ds", bm_ds, c.get("durasteel")),
        make_mesh_obj("fcab_dk", bm_dk, c.get("dark_chassis")),
        make_mesh_obj("fcab_sb", bm_sb, c.get("republic_slate")),
        make_mesh_obj("fcab_br", bm_br, c.get("aged_brass")),
        make_mesh_obj("fcab_cy", bm_cy, c.get("led_cyan")),
    ]


# ---------------------------------------------------------------------------
# 18. pr_env_info_terminal.glb — Iconic Gooseneck Old Republic Info Kiosk
#     Vanilla plc_infoterm: X=[-0.35,0.45], Y=[-0.33,0.16], Z=[0,1.55], screen faces -Y
# ---------------------------------------------------------------------------

def build_env_info_terminal(c: StarWarsMaterialCache) -> list[bpy.types.Object]:
    bm_ds, bm_dk, bm_br, bm_scr, bm_cy = bmesh.new(), bmesh.new(), bmesh.new(), bmesh.new(), bmesh.new()

    # Weighted octagonal pedestal foot at X=0, Y=0 (exact vanilla Sheet 2 row 6!)
    add_octa_prism(bm_dk, (0.0, 0.0, 0.055), (0.34, 0.34), 0.11, chamfer=0.45, bevel=0.012)
    add_octa_prism(bm_ds, (0.0, 0.0, 0.16), (0.24, 0.24), 0.12, chamfer=0.45, bevel=0.010, top_scale=0.82)
    add_torus_ring(bm_br, (0.0, 0.0, 0.22), 0.105, 0.012, major_segs=20, minor_segs=6)

    # Iconic C-curved Old Republic gooseneck structural spine sweeping left to X=-0.30 then over to X=+0.24!
    spine_pts = [
        (0.00, 0.00, 0.20),
        (-0.04, 0.02, 0.48),
        (-0.26, 0.06, 0.88),
        (-0.30, 0.07, 1.24),
        (-0.20, 0.05, 1.46),
        (0.05, 0.01, 1.50),
        (0.24, -0.05, 1.48),
    ]
    add_swept_polyline(bm_ds, spine_pts, 0.12, 0.14, up_hint=(0.0, 1.0, 0.0))
    # Dark inner conduit spline following the neck curve
    conduit_pts = [(p[0] + 0.05, p[1] + 0.04, p[2]) for p in spine_pts[1:5]]
    add_swept_polyline(bm_dk, conduit_pts, 0.048, 0.055, up_hint=(0.0, 1.0, 0.0))
    # Brass mechanical hinge collars at knee & shoulder bends
    for bp in [(-0.26, 0.06, 0.88), (-0.28, 0.06, 1.28)]:
        add_cylinder(bm_br, bp, 0.088, 0.088, 0.055, segs=16)

    # Cantilevered hooded Aurebesh directory screen head at X=[+0.02,+0.44], Y=[-0.31,-0.04], Z=[1.16,1.46]
    tilt = -0.32
    add_beveled_box(bm_dk, (0.23, -0.15, 1.32), (0.44, 0.14, 0.30), bevel=0.016, rot_xyz=(tilt, 0.0, 0.0))
    add_beveled_box(bm_ds, (0.23, -0.20, 1.465), (0.46, 0.20, 0.045), bevel=0.010, rot_xyz=(tilt, 0.0, 0.0))
    add_quad_panel(bm_scr, (0.23, -0.222, 1.335), 0.36, 0.22, rot_xyz=(tilt, 0.0, 0.0))
    # Compact lower interface keypad lip & indicator strip
    add_beveled_box(bm_ds, (0.23, -0.24, 1.19), (0.38, 0.085, 0.032), bevel=0.006, rot_xyz=(-0.62, 0.0, 0.0))
    add_beveled_box(bm_cy, (-0.31, 0.01, 1.14), (0.018, 0.065, 0.24), bevel=0.003, segs=1)

    return [
        make_mesh_obj("info_ds", bm_ds, c.get("durasteel")),
        make_mesh_obj("info_dk", bm_dk, c.get("dark_chassis")),
        make_mesh_obj("info_br", bm_br, c.get("aged_brass"), smooth=True),
        make_mesh_obj("info_scr", bm_scr, c.get("comm_screen")),
        make_mesh_obj("info_cy", bm_cy, c.get("led_cyan")),
    ]


# ---------------------------------------------------------------------------
# 19. pr_env_comm_panel.glb — Tall Freestanding Subspace Comm Console
#     Vanilla plc_commpanel: X=[-0.83,0.83], Y=[-0.43,0.36], Z=[0,1.80], front -Y
# ---------------------------------------------------------------------------

def build_env_comm_panel(c: StarWarsMaterialCache) -> list[bpy.types.Object]:
    bm_ds, bm_dk, bm_br, bm_rb, bm_scr, bm_cy, bm_am = (
        bmesh.new(), bmesh.new(), bmesh.new(), bmesh.new(), bmesh.new(), bmesh.new(), bmesh.new()
    )

    # Heavy stepped pedestal base & angled trunk column (Z=0.0..0.88)
    add_octa_prism(bm_dk, (0.0, 0.02, 0.08), (0.72, 0.56), 0.16, chamfer=0.35, bevel=0.016)
    add_tapered_box(bm_ds, (0.0, 0.04, 0.48), (0.58, 0.44), (0.46, 0.36), 0.68, bevel=0.018)
    add_louver_vent(bm_dk, bm_ds, (0.0, -0.175, 0.46), 0.34, 0.36, depth=0.022, n_slats=6)

    # Wide protruding Old Republic comm control desk deck (X=[-0.82,+0.82], Y=[-0.42,+0.24], Z=0.82..1.04)
    add_tapered_box(bm_dk, (0.0, -0.06, 0.90), (1.36, 0.46), (1.64, 0.62), 0.18, bevel=0.018)
    add_beveled_box(bm_ds, (0.0, -0.12, 0.995), (1.62, 0.56, 0.06), bevel=0.012, rot_xyz=(-0.34, 0.0, 0.0))
    add_beveled_box(bm_rb, (0.0, -0.24, 0.965), (1.42, 0.14, 0.022), bevel=0.005, segs=1, rot_xyz=(-0.34, 0.0, 0.0))
    # Tactile rotary brass comm-frequency dials & indicator keys along control deck
    for kx in (-0.56, -0.44, 0.44, 0.56):
        add_cylinder(bm_br, (kx, -0.14, 1.035), 0.036, 0.032, 0.035, segs=14, rot_xyz=(-0.34, 0.0, 0.0))
    for i in range(-4, 5):
        lbm = bm_cy if i % 3 != 0 else bm_am
        add_beveled_box(lbm, (i * 0.08, -0.16, 1.028), (0.052, 0.032, 0.018), bevel=0.003, segs=1, rot_xyz=(-0.34, 0.0, 0.0))

    # Solid structural rear stanchions & central conduit spine uniting desk deck to upper subspace screen!
    for sx in (-0.48, 0.48):
        add_beveled_box(bm_dk, (sx, 0.22, 1.02), (0.11, 0.16, 0.34), bevel=0.012)
    add_beveled_box(bm_ds, (0.0, 0.22, 1.02), (0.36, 0.18, 0.32), bevel=0.014)

    # Tall upright upper subspace display frame (Z=1.08..1.78, Y=+0.14..+0.34, front -Y)
    add_beveled_box(bm_dk, (0.0, 0.24, 1.44), (1.28, 0.16, 0.66), bevel=0.020)
    add_beveled_box(bm_ds, (0.0, 0.19, 1.765), (1.34, 0.24, 0.05), bevel=0.010)
    for sx in (-0.63, 0.63):
        add_beveled_box(bm_ds, (sx, 0.21, 1.44), (0.075, 0.22, 0.64), bevel=0.012)
        # Twin vertical micro-transceiver aerials on top flanks
        add_cylinder(bm_br, (sx, 0.26, 1.72), 0.024, 0.016, 0.14, segs=12)
    add_quad_panel(bm_scr, (0.0, 0.156, 1.445), 1.12, 0.54, rot_xyz=(0.0, 0.0, 0.0))

    return [
        make_mesh_obj("comm_ds", bm_ds, c.get("durasteel")),
        make_mesh_obj("comm_dk", bm_dk, c.get("dark_chassis")),
        make_mesh_obj("comm_br", bm_br, c.get("aged_brass"), smooth=True),
        make_mesh_obj("comm_rb", bm_rb, c.get("rubber_trim")),
        make_mesh_obj("comm_scr", bm_scr, c.get("comm_screen")),
        make_mesh_obj("comm_cy", bm_cy, c.get("led_cyan")),
        make_mesh_obj("comm_am", bm_am, c.get("led_amber")),
    ]


# ---------------------------------------------------------------------------
# 20. pr_env_pwr_conduit.glb — Inverted-U High-Voltage Power Conduit Arch
#     Vanilla plc_pwrcond: X=[-0.64,0.64], Y=[-0.14,0.11], Z=[0,0.77] (37 inst / 7 mods)
# ---------------------------------------------------------------------------

def build_env_pwr_conduit(c: StarWarsMaterialCache) -> list[bpy.types.Object]:
    bm_ds, bm_dk, bm_br, bm_rb, bm_am, bm_cy = (
        bmesh.new(), bmesh.new(), bmesh.new(), bmesh.new(), bmesh.new(), bmesh.new()
    )

    # Bolted octagonal floor anchor flanges at X=-0.52 and X=+0.52
    for sx in (-0.52, 0.52):
        add_octa_prism(bm_dk, (sx, -0.015, 0.045), (0.24, 0.24), 0.09, chamfer=0.40, bevel=0.008)
        add_torus_ring(bm_rb, (sx, -0.015, 0.105), 0.095, 0.014, major_segs=18, minor_segs=6)
    # Main mitered inverted-U armored conduit arch (exact vanilla Sheet 2 row 12 silhouette!)
    arch_pts = [
        (-0.52, -0.015, 0.08),
        (-0.52, -0.015, 0.56),
        (-0.40, -0.015, 0.68),
        (0.40, -0.015, 0.68),
        (0.52, -0.015, 0.56),
        (0.52, -0.015, 0.08),
    ]
    add_swept_polyline(bm_ds, arch_pts, 0.175, 0.175, up_hint=(0.0, 1.0, 0.0))
    # Heavy ribbed collar sleeves along arch legs & top manifold
    for sx in (-0.52, 0.52):
        for rz in (0.24, 0.42):
            add_torus_ring(bm_dk, (sx, -0.015, rz), 0.098, 0.016, major_segs=18, minor_segs=6)
    for bx in (-0.22, 0.0, 0.22):
        add_beveled_box(bm_dk, (bx, -0.015, 0.68), (0.065, 0.21, 0.195), bevel=0.008)

    # Twin inner vertical copper/brass high-voltage plasma busbars + ceramic insulators
    for ix in (-0.18, 0.18):
        add_cylinder(bm_br, (ix, -0.015, 0.34), 0.042, 0.042, 0.56, segs=16)
        add_cylinder(bm_dk, (ix, -0.015, 0.04), 0.068, 0.060, 0.08, segs=16)
        for iz in (0.20, 0.34, 0.48):
            add_torus_ring(bm_rb, (ix, -0.015, iz), 0.052, 0.012, major_segs=16, minor_segs=6)
        add_torus_ring(bm_cy if ix < 0 else bm_am, (ix, -0.015, 0.41), 0.048, 0.008, major_segs=16, minor_segs=6)
    # Cross tie-bar linking the busbars
    add_beveled_box(bm_dk, (0.0, -0.015, 0.34), (0.36, 0.06, 0.05), bevel=0.006)

    return [
        make_mesh_obj("pcond_ds", bm_ds, c.get("durasteel")),
        make_mesh_obj("pcond_dk", bm_dk, c.get("dark_chassis")),
        make_mesh_obj("pcond_br", bm_br, c.get("aged_brass"), smooth=True),
        make_mesh_obj("pcond_rb", bm_rb, c.get("rubber_trim"), smooth=True),
        make_mesh_obj("pcond_am", bm_am, c.get("led_amber"), smooth=True),
        make_mesh_obj("pcond_cy", bm_cy, c.get("led_cyan"), smooth=True),
    ]


# ---------------------------------------------------------------------------
# 21. pr_env_shelf_rack.glb — 4-Tier Industrial Armory & Warehouse Storage Rack
#     Vanilla plc_shelf001/02/03/04: X=[-1.76,1.73], Y=[-0.59,0.59], Z=[0,2.54]
# ---------------------------------------------------------------------------

def build_env_shelf_rack(c: StarWarsMaterialCache) -> list[bpy.types.Object]:
    bm_ds, bm_dk, bm_ol, bm_sb, bm_oc, bm_br = (
        bmesh.new(), bmesh.new(), bmesh.new(), bmesh.new(), bmesh.new(), bmesh.new()
    )

    # 6 heavy vertical structural corner & mid-span uprights (Z=0.0..2.52)
    for sx in (-1.70, 0.0, 1.70):
        for sy in (-0.54, 0.54):
            add_beveled_box(bm_dk, (sx, sy, 1.26), (0.068, 0.068, 2.52), bevel=0.008)
            add_beveled_box(bm_ds, (sx, sy, 0.025), (0.11, 0.11, 0.05), bevel=0.006)
    # End X-brace tension struts
    for sx in (-1.70, 1.70):
        add_tube_between(bm_ds, (sx, -0.52, 0.25), (sx, 0.52, 2.15), 0.016, segs=8)
        add_tube_between(bm_ds, (sx, 0.52, 0.25), (sx, -0.52, 2.15), 0.016, segs=8)

    # 4 heavy flanged durasteel shelf decks (Z=0.20, 0.84, 1.48, 2.12)
    shelf_zs = (0.20, 0.84, 1.48, 2.12)
    for sz in shelf_zs:
        add_beveled_box(bm_ds, (0.0, 0.0, sz), (3.44, 1.08, 0.055), bevel=0.008)
        for sy in (-0.545, 0.545):
            add_beveled_box(bm_dk, (0.0, sy, sz - 0.015), (3.46, 0.025, 0.075), bevel=0.004)

    # Richly stocked clean-room Star Wars supplies across all 4 tiers (zero overlapping!)
    # Tier 1 (Z=0.23): heavy cargo crates & fuel cylinders
    for cx, cy, sx_w, sy_d, sz_h, yaw, tbm in [
        (-1.24, -0.06, 0.68, 0.62, 0.44, 0.05, bm_ol),
        (-0.46, 0.04, 0.62, 0.56, 0.40, -0.06, bm_sb),
        (0.48, -0.04, 0.72, 0.60, 0.46, 0.03, bm_ol),
        (1.26, 0.06, 0.56, 0.58, 0.42, -0.08, bm_oc),
    ]:
        add_beveled_box(tbm, (cx, cy, 0.228 + sz_h * 0.5), (sx_w, sy_d, sz_h), bevel=0.016, rot_xyz=(0.0, 0.0, yaw))
        add_beveled_box(bm_dk, (cx, cy, 0.228 + sz_h - 0.03), (sx_w * 0.96, sy_d * 0.96, 0.045), bevel=0.008, rot_xyz=(0.0, 0.0, yaw))

    # Tier 2 (Z=0.87): ribbed plasteel canisters & parts bins
    for cx, cy in [(-1.38, -0.14), (-1.34, 0.24), (-0.94, 0.02)]:
        add_cylinder(bm_sb, (cx, cy, 0.868 + 0.22), 0.16, 0.16, 0.44, segs=16)
        add_torus_ring(bm_br, (cx, cy, 0.868 + 0.34), 0.164, 0.010, major_segs=16, minor_segs=6)
    for cx, cy, w, d, h, tbm in [
        (-0.34, -0.05, 0.54, 0.48, 0.36, bm_dk),
        (0.36, 0.04, 0.58, 0.52, 0.38, bm_ol),
        (1.06, -0.08, 0.62, 0.50, 0.34, bm_oc),
    ]:
        add_beveled_box(tbm, (cx, cy, 0.868 + h * 0.5), (w, d, h), bevel=0.014)

    # Tier 3 (Z=1.51): equipment foot-cases, brass gas bottles & ammo/data boxes
    for cx, cy, w, d, h, yaw, tbm in [
        (-1.26, 0.02, 0.58, 0.46, 0.32, 0.10, bm_oc),
        (-0.56, -0.08, 0.52, 0.44, 0.38, -0.05, bm_ds),
        (0.42, 0.06, 0.66, 0.50, 0.34, 0.06, bm_sb),
    ]:
        add_beveled_box(tbm, (cx, cy, 1.508 + h * 0.5), (w, d, h), bevel=0.014, rot_xyz=(0.0, 0.0, yaw))
    for cx, cy in [(1.04, -0.12), (1.36, 0.12), (1.38, -0.18)]:
        add_cylinder(bm_br, (cx, cy, 1.508 + 0.20), 0.11, 0.11, 0.40, segs=14)
        add_cylinder(bm_dk, (cx, cy, 1.508 + 0.42), 0.05, 0.04, 0.06, segs=12)

    # Tier 4 (Z=2.15): top reserve storage containers (staying cleanly under Z=2.52!)
    for cx, cy, w, d, h, tbm in [
        (-1.18, 0.0, 0.68, 0.54, 0.32, bm_ol),
        (-0.34, 0.04, 0.58, 0.48, 0.30, bm_dk),
        (0.54, -0.06, 0.62, 0.52, 0.32, bm_sb),
        (1.28, 0.04, 0.52, 0.46, 0.28, bm_oc),
    ]:
        add_beveled_box(tbm, (cx, cy, 2.148 + h * 0.5), (w, d, h), bevel=0.014)

    return [
        make_mesh_obj("shlf_ds", bm_ds, c.get("durasteel")),
        make_mesh_obj("shlf_dk", bm_dk, c.get("dark_chassis")),
        make_mesh_obj("shlf_ol", bm_ol, c.get("republic_olive")),
        make_mesh_obj("shlf_sb", bm_sb, c.get("republic_slate")),
        make_mesh_obj("shlf_oc", bm_oc, c.get("cargo_ochre")),
        make_mesh_obj("shlf_br", bm_br, c.get("aged_brass"), smooth=True),
    ]


PACK_2_BUILDERS = [
    ("pr_env_locker_tall", build_env_locker_tall, 0.0),
    ("pr_env_nil_locker", build_env_nil_locker, 0.0),
    ("pr_env_chair_exec", build_env_chair_exec, 0.0),
    ("pr_env_chair_cantina", build_env_chair_cantina, 0.0),
    ("pr_env_office_desk", build_env_office_desk, 0.0),
    ("pr_env_ex_desk", build_env_ex_desk, 0.0),
    ("pr_env_file_cabinet", build_env_file_cabinet, 0.0),
    ("pr_env_info_terminal", build_env_info_terminal, 0.0),
    ("pr_env_comm_panel", build_env_comm_panel, 0.0),
    ("pr_env_pwr_conduit", build_env_pwr_conduit, 0.0),
    ("pr_env_shelf_rack", build_env_shelf_rack, 0.0),
]
