"""
Project Redemption — Headless Blender 4.5 + AMD RX 7900 XTX HIP GPU Cycles-Baked
Multi-Faction 3951 BBY Canon Armada (`build_faction_fleets.py`)

Builds and 2048x2048 Cycles-bakes 16 iconic Legends 3951 BBY starships across:
  - Sith Empire: `sith_interceptor`, `herald_gunship`, `interdictor_cruiser`, `centurion_dreadnought`
  - Republic Navy: `foray_cruiser`, `inexpugnable_carrier`, `republic_battleship`
  - Mandalorian Neo-Crusaders: `mando_davaab`, `mando_basilisk`, `mando_jehaveyir`, `mando_kandosii`
  - Hutt Cartel: `hutt_fighter`, `hutt_yacht`, `hutt_cruiser`
  - Exchange Syndicate: `exchange_fighter`, `exchange_yacht`

All coordinate conventions match `space_combat.rs` (`+X` right, `+Y` forward, `+Z` up in Blender
-> glTF `export_yup=True` -> Engine `+X` right, `+Y` up, `-Z` forward).
"""

import argparse
import math
import os
import sys

SCRIPT_DIR = os.path.dirname(os.path.abspath(__file__))
if SCRIPT_DIR not in sys.path:
    sys.path.insert(0, SCRIPT_DIR)

import bmesh
import bpy
from mathutils import Matrix, Vector

from build_hero_ships import (
    add_canopy_with_interior,
    add_capital_ilm_greebles,
    add_fighter_ilm_detail,
    add_ilm_engine_nacelle,
    add_laser_cannon,
    add_parabolic_dish,
    bake_and_export_glb,
    bm_airfoil_wing,
    bm_box,
    bm_cylinder_between,
    bm_ellipsoid,
    bm_loft_rings,
    make_emissive_material,
    make_glass_material,
    make_ilm_bake_material,
    make_obj,
    populate_trench_greebles,
    reset_scene,
    ring_ellipse_at_y,
    ring_xz_at_y,
)


def add_turbolaser_barbette(hull_objs, mat_armor, mat_dark, center, scale=1.0, yaw=0.0):
    cx, cy, cz = center
    hull_objs.append(
        make_obj("TurboBase", bm_ellipsoid(center, (2.2 * scale, 2.5 * scale, 1.5 * scale), 20, 8, half_top=True), mat_armor)
    )
    ca, sa = math.cos(yaw), math.sin(yaw)
    fwd = Vector((sa, ca, 0.0))
    right = Vector((ca, -sa, 0.0))
    for side in (-0.75 * scale, 0.75 * scale):
        p0 = Vector(center) + right * side + fwd * (1.2 * scale) + Vector((0, 0, 0.85 * scale))
        p1 = p0 + fwd * (5.6 * scale) + Vector((0, 0, 0.25 * scale))
        hull_objs.append(make_obj("TurboBarrel", bm_cylinder_between(p0, p1, 0.34 * scale, 0.20 * scale, 10), mat_dark))


def add_window_row(hull_objs, extra_objs, mat_dark, mat_win, p0, p1, count, size_x, size_y, size_z, normal_dir):
    v0, v1 = Vector(p0), Vector(p1)
    n = Vector(normal_dir).normalized()
    mid = (v0 + v1) * 0.5
    span = (v1 - v0).length
    # Recessed dark structural frame backing
    frame_half = (
        max(size_x, abs(v1.x - v0.x) * 0.52),
        max(size_y, abs(v1.y - v0.y) * 0.52),
        max(size_z, abs(v1.z - v0.z) * 0.52),
    )
    hull_objs.append(make_obj("WinFrame", bm_box(mid, frame_half), mat_dark))
    for i in range(count):
        t = (i + 0.5) / max(1, count)
        p = v0.lerp(v1, t) + n * 0.18
        extra_objs.append(make_obj("WinPane", bm_box(p, (size_x * 0.44, size_y * 0.44, size_z * 0.44)), mat_win))


# ================================================================================================
# SITH EMPIRE FLEET (4 VESSELS)
# ================================================================================================

def build_sith_interceptor(out_path, res=2048):
    """Curved brushed-chrome & obsidian Sith Empire Twin-Foil Interceptor (`sith_interceptor.glb`)."""
    reset_scene()
    hull_objs, extra_objs = [], []

    mat_chrome = make_ilm_bake_material("Sith_Chrome", (0.56, 0.60, 0.68), (0.44, 0.48, 0.56), base_rough=0.20, base_metal=0.88, bevel_rad=0.02, ao_dist=1.1, panel_scale=0.95)
    mat_obs = make_ilm_bake_material("Sith_Obsidian", (0.14, 0.16, 0.20), (0.10, 0.11, 0.15), base_rough=0.30, base_metal=0.72, bevel_rad=0.018, ao_dist=1.0, panel_scale=1.1)
    mat_red = make_ilm_bake_material("Sith_Crimson", (0.52, 0.06, 0.06), (0.38, 0.04, 0.04), base_rough=0.34, base_metal=0.26, bevel_rad=0.015, ao_dist=0.9, panel_scale=1.2)
    mat_ti = make_ilm_bake_material("Sith_Ti", (0.34, 0.37, 0.43), (0.24, 0.27, 0.32), base_rough=0.22, base_metal=0.88, bevel_rad=0.014, ao_dist=0.9, is_greeble=True)
    mat_dark = make_ilm_bake_material("Sith_Dark", (0.09, 0.10, 0.13), (0.06, 0.07, 0.09), base_rough=0.54, base_metal=0.56, bevel_rad=0.014, ao_dist=0.8, is_greeble=True)
    mat_glass = make_glass_material("CanopyGlass")
    mat_eng_em = make_emissive_material("Emissive_SithEng", (1.0, 0.20, 0.55), 3.8)
    mat_gun_em = make_emissive_material("Emissive_SithGun", (1.0, 0.10, 0.08), 3.4)
    mat_hud_em = make_emissive_material("Emissive_CockpitDim", (1.0, 0.18, 0.12), 1.9)

    # Central armored obsidian torpedo-pod fuselage
    core = [
        ring_ellipse_at_y(0.0, 0.0,  3.85, 0.28, 0.24, 32, 2.2),
        ring_ellipse_at_y(0.0, 0.04, 1.85, 0.92, 0.72, 32, 2.4),
        ring_ellipse_at_y(0.0, 0.06, -1.25, 1.12, 0.86, 32, 2.4),
        ring_ellipse_at_y(0.0, 0.02, -4.15, 0.96, 0.74, 32, 2.2),
        ring_ellipse_at_y(0.0, 0.0, -5.05, 0.68, 0.52, 32, 2.0),
    ]
    hull_objs.append(make_obj("SithCore", bm_loft_rings(core, True, True), mat_obs, bevel_w=0.03))
    add_canopy_with_interior(hull_objs, extra_objs, mat_ti, mat_dark, mat_glass, mat_hud_em, (0.0, 1.05, 0.68), (0.64, 1.48, 0.42))
    hull_objs.append(make_obj("SpineFin", bm_box((0.0, -2.15, 0.92), (0.14, 1.65, 0.26)), mat_red, bevel_w=0.02))

    # Iconic KOTOR Curved Crescent-Blade Chrome Twin Foils!
    for sx in (-1.0, 1.0):
        # Swept twin pylon arms out to crescent blade roots
        hull_objs.append(make_obj("PylonArm", bm_airfoil_wing((sx * 0.95, -0.45, 0.06), 2.85, 0.34, (sx * 2.85, -0.95, 0.06), 2.35, 0.26), mat_obs, bevel_w=0.02))
        # Upper & Lower curved chrome crescent scissor blades sweeping far forward into dagger tips!
        for sz in (1.0, -1.0):
            foil_pts = [
                ((sx * 2.75, -2.45, sz * 0.14), 2.65, 0.22),
                ((sx * 4.25, -0.65, sz * 1.15), 2.45, 0.19),
                ((sx * 5.05,  2.15, sz * 1.65), 1.95, 0.15),
                ((sx * 4.35,  4.85, sz * 1.10), 1.20, 0.10),
                ((sx * 3.15,  6.10, sz * 0.36), 0.42, 0.06),
            ]
            for i in range(len(foil_pts) - 1):
                (c0, ch0, th0), (c1, ch1, th1) = foil_pts[i], foil_pts[i + 1]
                hull_objs.append(make_obj("CrescentFoil", bm_airfoil_wing(c0, ch0, th0, c1, ch1, th1, up_dir=(sx * 0.22, 0, sz * 0.97)), mat_chrome, bevel_w=0.018))
            # Crimson edge trim rib along outer blade spine
            hull_objs.append(make_obj("BladeTrim", bm_box((sx * 4.72, 1.25, sz * 1.48), (0.12, 1.65, 0.07)), mat_red, bevel_w=0.01))
        # Twin heavy nose/pylon laser cannons & twin rear violet-crimson ion engines
        add_laser_cannon(hull_objs, extra_objs, mat_ti, mat_dark, mat_gun_em, (sx * 2.85, 0.85, 0.04), 2.65, 0.088)
        add_ilm_engine_nacelle(hull_objs, extra_objs, mat_ti, mat_ti, mat_dark, mat_eng_em, (sx * 0.62, -5.05, 0.04), 0.54, 1.15, petals=14)

    add_fighter_ilm_detail(hull_objs, extra_objs, mat_ti, mat_dark, mat_red, fuse_w=1.08, dorsal_z=0.82, ventral_z=-0.76, y_louver=-2.45, pylon_x=1.85, pylon_y=-0.65, pylon_z=-0.16, wingtip_x=5.08, wingtip_y=2.15, wingtip_z=1.65, scale=0.95, seed=401)
    bake_and_export_glb("sith_interceptor", hull_objs, extra_objs, os.path.join(out_path, "sith_interceptor.glb"), res=res)


def build_herald_gunship(out_path, res=2048):
    """3951 BBY *Herald*-class Armored Assault Shuttle / Heavy Gunship (`herald_gunship.glb`)."""
    reset_scene()
    hull_objs, extra_objs = [], []

    mat_arm = make_ilm_bake_material("Herald_Armor", (0.28, 0.31, 0.36), (0.21, 0.24, 0.29), base_rough=0.34, base_metal=0.66, bevel_rad=0.03, ao_dist=1.6, panel_scale=0.68)
    mat_red = make_ilm_bake_material("Herald_Crimson", (0.50, 0.08, 0.06), (0.38, 0.06, 0.05), base_rough=0.40, base_metal=0.22, bevel_rad=0.022, ao_dist=1.2, panel_scale=0.85)
    mat_ti = make_ilm_bake_material("Herald_Ti", (0.36, 0.40, 0.46), (0.27, 0.30, 0.35), base_rough=0.24, base_metal=0.86, bevel_rad=0.018, ao_dist=1.0, is_greeble=True)
    mat_dark = make_ilm_bake_material("Herald_Dark", (0.11, 0.12, 0.15), (0.08, 0.09, 0.11), base_rough=0.56, base_metal=0.54, bevel_rad=0.016, ao_dist=0.9, is_greeble=True)
    mat_glass = make_glass_material("CanopyGlass")
    mat_eng_em = make_emissive_material("Emissive_HeraldEng", (1.0, 0.38, 0.12), 3.6)
    mat_gun_em = make_emissive_material("Emissive_HeraldGun", (1.0, 0.14, 0.10), 3.2)
    mat_hud_em = make_emissive_material("Emissive_CockpitDim", (1.0, 0.48, 0.16), 1.8)

    body = [
        ring_xz_at_y(0.0, -0.35,  8.65, 0.92, 0.72, 0.64, 0.62, 0.78),
        ring_xz_at_y(0.0, -0.10,  5.20, 1.85, 1.35, 1.15, 0.65, 0.80),
        ring_xz_at_y(0.0,  0.10,  1.20, 2.55, 1.92, 1.48, 0.68, 0.82),
        ring_xz_at_y(0.0,  0.08, -4.40, 2.68, 1.98, 1.52, 0.70, 0.82),
        ring_xz_at_y(0.0,  0.00, -7.85, 2.25, 1.62, 1.32, 0.74, 0.84),
    ]
    hull_objs.append(make_obj("HeraldHull", bm_loft_rings(body, True, True), mat_arm, bevel_w=0.06, bevel_seg=3))
    add_canopy_with_interior(hull_objs, extra_objs, mat_ti, mat_dark, mat_glass, mat_hud_em, (0.0, 4.95, 1.25), (1.18, 2.05, 0.62))
    # Towering Sith/Herald dorsal sail stabilizer fin with crimson tactical band!
    hull_objs.append(make_obj("DorsalSail", bm_airfoil_wing((0.0, -1.85, 1.95), 7.65, 0.44, (0.0, -5.85, 7.65), 2.55, 0.18, (1, 0, 0)), mat_arm, bevel_w=0.03))
    hull_objs.append(make_obj("SailCrimson", bm_airfoil_wing((0.0, -3.55, 4.35), 5.35, 0.48, (0.0, -4.85, 6.05), 3.85, 0.36, (1, 0, 0)), mat_red, bevel_w=0.018))
    hull_objs.append(make_obj("DorsalTurret", bm_ellipsoid((0.0, 1.25, 2.15), (0.95, 1.05, 0.56), 20, 8, half_top=True), mat_ti))
    add_laser_cannon(hull_objs, extra_objs, mat_ti, mat_dark, mat_gun_em, (0.0, 1.95, 2.28), 2.15, 0.09)

    for sx in (-1.0, 1.0):
        # Swept armored assault wings + missile rocket pods + heavy chin autocannons!
        hull_objs.append(make_obj("AssaultWing", bm_airfoil_wing((sx * 2.45, -1.25, -0.15), 6.25, 0.52, (sx * 8.65, -4.45, -1.65), 2.45, 0.22, (sx * 0.22, 0, 0.97)), mat_arm, bevel_w=0.03))
        hull_objs.append(make_obj("WingRed", bm_box((sx * 5.25, -2.75, -0.68), (1.35, 1.85, 0.08), rot=(0.0, sx * 0.22, 0.0)), mat_red, bevel_w=0.015))
        hull_objs.append(make_obj("RocketPod", bm_cylinder_between((sx * 3.45, 2.35, -0.95), (sx * 3.45, -1.95, -0.95), 0.56, 0.62, 18), mat_dark, bevel_w=0.02))
        add_laser_cannon(hull_objs, extra_objs, mat_ti, mat_dark, mat_gun_em, (sx * 8.65, -3.55, -1.65), 3.05, 0.115)
        add_laser_cannon(hull_objs, extra_objs, mat_ti, mat_dark, mat_gun_em, (sx * 1.48, 5.25, -0.78), 2.85, 0.105)
        add_ilm_engine_nacelle(hull_objs, extra_objs, mat_ti, mat_ti, mat_dark, mat_eng_em, (sx * 1.55, -8.15, 0.22), 0.95, 1.85, petals=16)

    add_fighter_ilm_detail(hull_objs, extra_objs, mat_ti, mat_dark, mat_red, fuse_w=2.45, dorsal_z=1.96, ventral_z=-1.48, y_louver=-2.65, pylon_x=5.25, pylon_y=-2.65, pylon_z=-0.95, wingtip_x=8.70, wingtip_y=-4.45, wingtip_z=-1.65, scale=1.55, seed=402)
    bake_and_export_glb("herald_gunship", hull_objs, extra_objs, os.path.join(out_path, "herald_gunship.glb"), res=res)


def build_interdictor_cruiser(out_path, res=2048):
    """3951 BBY Sith *Interdictor*-class Cruiser (*Leviathan* class with 4 gravity-well globes!)."""
    reset_scene()
    hull_objs, extra_objs = [], []

    mat_hull = make_ilm_bake_material("Int_Hull", (0.42, 0.45, 0.50), (0.33, 0.36, 0.41), base_rough=0.36, base_metal=0.58, bevel_rad=0.28, ao_dist=14.0, panel_scale=0.055)
    mat_dark = make_ilm_bake_material("Int_Dark", (0.14, 0.16, 0.20), (0.10, 0.11, 0.15), base_rough=0.56, base_metal=0.56, bevel_rad=0.16, ao_dist=8.0, panel_scale=0.18, is_greeble=True)
    mat_ti = make_ilm_bake_material("Int_Ti", (0.34, 0.37, 0.43), (0.26, 0.29, 0.34), base_rough=0.26, base_metal=0.84, bevel_rad=0.16, ao_dist=8.0, panel_scale=0.14, is_greeble=True)
    mat_red = make_ilm_bake_material("Int_SithRed", (0.48, 0.08, 0.08), (0.36, 0.06, 0.06), base_rough=0.40, base_metal=0.24, bevel_rad=0.20, ao_dist=10.0, panel_scale=0.08)
    mat_win = make_emissive_material("Emissive_IntWin", (1.0, 0.42, 0.18), 3.0)
    mat_grav = make_emissive_material("Emissive_GravGlow", (0.44, 0.68, 1.0), 2.4)
    mat_eng = make_emissive_material("Emissive_IntEng", (1.0, 0.42, 0.12), 3.6)

    # Iconic sharp dagger-wedge hull (+Y prow = +78, -Y stern = -66)
    rings = [
        ring_xz_at_y(0.0, 0.0,  78.0,  2.8,  2.2,  2.0, 0.56, 0.60),
        ring_xz_at_y(0.0, 0.2,  48.0, 14.2,  6.2,  5.2, 0.62, 0.66),
        ring_xz_at_y(0.0, 0.4,  12.0, 26.8,  9.8,  8.2, 0.68, 0.72),
        ring_xz_at_y(0.0, 0.4, -26.0, 32.5, 11.4,  9.4, 0.70, 0.74),
        ring_xz_at_y(0.0, 0.2, -52.0, 27.0,  9.8,  8.0, 0.74, 0.76),
        ring_xz_at_y(0.0, 0.0, -64.0, 20.5,  8.2,  6.8, 0.78, 0.80),
    ]
    hull_objs.append(make_obj("InterdictorHull", bm_loft_rings(rings, True, True), mat_hull, bevel_w=0.55))

    # Central dark spine terrace + elevated command bridge citadel with crimson-orange slit viewport!
    hull_objs.append(make_obj("SpineDeck", bm_box((0.0, -12.0, 11.2), (10.8, 38.0, 3.2)), mat_dark, bevel_w=0.42))
    hull_objs.append(make_obj("BridgeNeck", bm_box((0.0, -28.0, 17.5), (8.2, 14.5, 4.2)), mat_dark, bevel_w=0.35))
    hull_objs.append(make_obj("BridgeHead", bm_box((0.0, -28.0, 23.2), (14.5, 9.2, 3.2)), mat_hull, bevel_w=0.40))
    add_window_row(hull_objs, extra_objs, mat_dark, mat_win, (-10.5, -18.6, 23.4), (10.5, -18.6, 23.4), 10, 1.4, 0.4, 0.8, (0, 1, 0))
    hull_objs.append(make_obj("VentralKeel", bm_box((0.0, -8.0, -10.8), (6.5, 34.0, 3.4)), mat_dark, bevel_w=0.38))

    # FOUR ICONIC CAGED GRAVITY-WELL PROJECTOR DOMES (2 dorsal, 2 ventral/flank)!
    for sx in (-1.0, 1.0):
        # Dorsal gravity-well blister + armored cage ribs
        gc_top = (sx * 16.5, -6.0, 9.2)
        hull_objs.append(make_obj("GravDomeTop", bm_ellipsoid(gc_top, (7.4, 7.4, 6.8), 28, 14), mat_ti))
        extra_objs.append(make_obj("GravRingTop", bm_cylinder_between((sx * 16.5, -6.0, 15.6), (sx * 16.5, -6.0, 16.4), 2.4, 1.8, 18), mat_grav))
        # Aft/flank secondary gravity-well globe
        gc_aft = (sx * 18.5, -24.0, 6.2)
        hull_objs.append(make_obj("GravDomeAft", bm_ellipsoid(gc_aft, (6.2, 6.2, 5.8), 24, 12), mat_ti))
        # Side mechanical hangar trenches + turbolaser batteries + Sith crimson chevrons!
        hull_objs.append(make_obj("FlankTrench", bm_box((sx * 28.5, -14.0, 0.0), (2.2, 32.0, 2.2)), mat_dark))
        add_window_row(hull_objs, extra_objs, mat_dark, mat_win, (sx * 24.0, 16.0, 4.5), (sx * 28.0, -40.0, 4.5), 11, 0.5, 2.2, 0.7, (sx, 0, 0))
        hull_objs.append(make_obj("ProwStripe", bm_box((sx * 9.5, 36.0, 6.8), (2.2, 16.0, 0.6)), mat_red, bevel_w=0.14))
        add_turbolaser_barbette(hull_objs, mat_ti, mat_dark, (sx * 13.5, 22.0, 8.8), 1.35)
        add_turbolaser_barbette(hull_objs, mat_ti, mat_dark, (sx * 24.5, -36.0, 9.6), 1.25)
        # Quad stern drives (matching `space_combat.rs` bells!)
        add_ilm_engine_nacelle(hull_objs, extra_objs, mat_ti, mat_ti, mat_dark, mat_eng, (sx * 11.5, -66.0, 1.8), 4.6, 12.0, petals=16)
        add_ilm_engine_nacelle(hull_objs, extra_objs, mat_ti, mat_ti, mat_dark, mat_eng, (sx * 5.8, -66.0, -3.2), 4.0, 11.0, petals=16)

    add_capital_ilm_greebles(hull_objs, extra_objs, mat_ti, mat_dark, mat_red, deck_z=10.2, ventral_z=-9.2, y_front=52.0, y_back=-54.0, half_w=25.0, bridge_pos=(0.0, -28.0, 26.4), bridge_span=11.0, scale=0.88, seed=403)
    bake_and_export_glb("interdictor_cruiser", hull_objs, extra_objs, os.path.join(out_path, "interdictor_cruiser.glb"), res=res)


def build_centurion_dreadnought(out_path, res=2048):
    """3951 BBY True Sith *Centurion*-class Battlecruiser / Dreadnought (*Ravager* class)."""
    reset_scene()
    hull_objs, extra_objs = [], []

    mat_dark_hull = make_ilm_bake_material("Cent_Obsidian", (0.22, 0.24, 0.29), (0.16, 0.18, 0.23), base_rough=0.34, base_metal=0.72, bevel_rad=0.35, ao_dist=18.0, panel_scale=0.042)
    mat_slate = make_ilm_bake_material("Cent_Slate", (0.34, 0.37, 0.44), (0.26, 0.29, 0.35), base_rough=0.30, base_metal=0.76, bevel_rad=0.24, ao_dist=12.0, panel_scale=0.06)
    mat_dark = make_ilm_bake_material("Cent_Trench", (0.10, 0.11, 0.15), (0.07, 0.08, 0.11), base_rough=0.58, base_metal=0.54, bevel_rad=0.18, ao_dist=10.0, is_greeble=True)
    mat_red = make_ilm_bake_material("Cent_Crimson", (0.46, 0.06, 0.08), (0.34, 0.04, 0.06), base_rough=0.38, base_metal=0.28, bevel_rad=0.22, ao_dist=10.0, panel_scale=0.07)
    mat_win = make_emissive_material("Emissive_SithSlit", (1.0, 0.24, 0.42), 3.2)
    mat_eng = make_emissive_material("Emissive_CentEng", (0.95, 0.28, 0.85), 3.8)

    # Colossal tiered obsidian dagger-battleship (+Y = +118 prow -> -Y = -102 stern)
    rings = [
        ring_xz_at_y(0.0, 0.0,  118.0,  4.8,  3.2,  2.8, 0.52, 0.56),
        ring_xz_at_y(0.0, 0.5,   82.0, 18.5,  8.8,  7.4, 0.60, 0.64),
        ring_xz_at_y(0.0, 1.0,   32.0, 34.0, 14.5, 11.8, 0.66, 0.70),
        ring_xz_at_y(0.0, 1.2,  -28.0, 42.5, 17.2, 13.8, 0.68, 0.72),
        ring_xz_at_y(0.0, 0.8,  -76.0, 36.0, 15.2, 12.2, 0.72, 0.76),
        ring_xz_at_y(0.0, 0.4, -100.0, 27.5, 12.6, 10.4, 0.78, 0.80),
    ]
    hull_objs.append(make_obj("CenturionHull", bm_loft_rings(rings, True, True), mat_dark_hull, bevel_w=0.72))

    # Stepped Star-Destroyer-style multi-deck armor pyramid + looming Sith Command Bridge Citadel!
    hull_objs.append(make_obj("Terrace1", bm_box((0.0, -14.0, 16.8), (22.0, 62.0, 4.4)), mat_slate, bevel_w=0.55))
    hull_objs.append(make_obj("Terrace2", bm_box((0.0, -24.0, 22.0), (14.5, 42.0, 3.6)), mat_dark_hull, bevel_w=0.45))
    hull_objs.append(make_obj("BridgeNeck", bm_box((0.0, -44.0, 29.5), (9.5, 18.0, 5.8)), mat_dark, bevel_w=0.40))
    hull_objs.append(make_obj("BridgeCitadel", bm_box((0.0, -44.0, 36.8), (18.5, 11.5, 4.0)), mat_slate, bevel_w=0.48))
    add_window_row(hull_objs, extra_objs, mat_dark, mat_win, (-14.0, -32.2, 37.0), (14.0, -32.2, 37.0), 12, 1.6, 0.5, 0.9, (0, 1, 0))
    hull_objs.append(make_obj("ShieldDome", bm_ellipsoid((0.0, 22.0, 20.5), (9.6, 9.6, 8.8), 30, 14, half_top=True), mat_slate))
    # Glowing Sith prow super-cannon plasma core slit
    extra_objs.append(make_obj("ProwPlasmaCore", bm_box((0.0, 118.4, 0.4), (3.2, 0.8, 1.8)), mat_win))

    for sx in (-1.0, 1.0):
        # Twin angled prow blade wings + deep mechanical flanking trenches + crimson war stripes!
        hull_objs.append(make_obj("ProwArm", bm_box((sx * 16.5, 58.0, 5.2), (4.6, 36.0, 2.8), rot=(0.0, 0.0, -sx * 0.24)), mat_slate, bevel_w=0.45))
        hull_objs.append(make_obj("CrimsonStripe", bm_box((sx * 25.0, -18.0, 14.8), (3.6, 46.0, 1.2)), mat_red, bevel_w=0.22))
        hull_objs.append(make_obj("SideTrench", bm_box((sx * 38.0, -24.0, 1.0), (2.6, 56.0, 3.2)), mat_dark))
        for ti in range(12):
            ty = 26.0 - ti * 9.5
            hull_objs.append(make_obj("TrenchRib", bm_box((sx * 40.0, ty, 1.0), (1.0, 1.2, 3.4)), mat_slate))
        add_window_row(hull_objs, extra_objs, mat_dark, mat_win, (sx * 22.2, 34.0, 17.0), (sx * 22.2, -62.0, 17.0), 14, 0.5, 2.8, 0.8, (sx, 0, 0))
        for ty in (44.0, 6.0, -34.0):
            add_turbolaser_barbette(hull_objs, mat_slate, mat_dark, (sx * 24.5, ty, 15.8), 1.65)
        # 6 Colossal Stern Drives (matching `space_combat.rs` bells!)
        add_ilm_engine_nacelle(hull_objs, extra_objs, mat_slate, mat_slate, mat_dark, mat_eng, (sx * 19.5, -104.0, 3.8), 6.2, 16.0, petals=18)
        add_ilm_engine_nacelle(hull_objs, extra_objs, mat_slate, mat_slate, mat_dark, mat_eng, (sx * 12.5, -104.0, -4.8), 5.4, 15.0, petals=18)
    add_ilm_engine_nacelle(hull_objs, extra_objs, mat_slate, mat_slate, mat_dark, mat_eng, (0.0, -104.0, 4.6), 6.6, 17.0, petals=18)
    add_ilm_engine_nacelle(hull_objs, extra_objs, mat_slate, mat_slate, mat_dark, mat_eng, (0.0, -104.0, -4.6), 5.8, 16.0, petals=18)

    add_capital_ilm_greebles(hull_objs, extra_objs, mat_slate, mat_dark, mat_red, deck_z=16.5, ventral_z=-13.8, y_front=76.0, y_back=-82.0, half_w=34.0, bridge_pos=(0.0, -44.0, 40.8), bridge_span=14.5, scale=1.22, seed=404)
    bake_and_export_glb("centurion_dreadnought", hull_objs, extra_objs, os.path.join(out_path, "centurion_dreadnought.glb"), res=res)


# ================================================================================================
# REPUBLIC NAVY CAPITAL FLEET (3 VESSELS)
# ================================================================================================

def build_foray_cruiser(out_path, res=2048):
    """3951 BBY Republic *Foray*-class Blockade Runner / Escort Frigate (`foray_cruiser.glb`)."""
    reset_scene()
    hull_objs, extra_objs = [], []

    mat_rep = make_ilm_bake_material("Foray_White", (0.76, 0.77, 0.80), (0.66, 0.68, 0.72), base_rough=0.36, base_metal=0.30, bevel_rad=0.18, ao_dist=8.0, panel_scale=0.12)
    mat_red = make_ilm_bake_material("Foray_Crimson", (0.54, 0.09, 0.07), (0.42, 0.07, 0.055), base_rough=0.40, base_metal=0.20, bevel_rad=0.14, ao_dist=6.0, panel_scale=0.14)
    mat_ti = make_ilm_bake_material("Foray_Ti", (0.38, 0.41, 0.47), (0.28, 0.31, 0.36), base_rough=0.26, base_metal=0.84, bevel_rad=0.10, ao_dist=5.0, is_greeble=True)
    mat_dark = make_ilm_bake_material("Foray_Dark", (0.14, 0.16, 0.20), (0.10, 0.11, 0.15), base_rough=0.56, base_metal=0.54, bevel_rad=0.10, ao_dist=5.0, is_greeble=True)
    mat_win = make_emissive_material("Emissive_ForayWin", (1.0, 0.66, 0.26), 2.8)
    mat_eng = make_emissive_material("Emissive_ForayEng", (1.0, 0.44, 0.12), 3.6)

    rings = [
        ring_xz_at_y(0.0, 0.0,  46.0,  3.2, 2.4, 2.2, 0.64, 0.68),
        ring_xz_at_y(0.0, 0.4,  26.0,  7.4, 4.6, 3.8, 0.68, 0.72),
        ring_xz_at_y(0.0, 0.6,  -2.0, 10.2, 5.8, 4.8, 0.72, 0.74),
        ring_xz_at_y(0.0, 0.4, -30.0,  9.6, 5.4, 4.6, 0.74, 0.76),
        ring_xz_at_y(0.0, 0.0, -44.0,  7.4, 4.4, 3.8, 0.78, 0.80),
    ]
    hull_objs.append(make_obj("ForayHull", bm_loft_rings(rings, True, True), mat_rep, bevel_w=0.35))
    # Iconic dorsal swept crimson fin + ventral armored sensor/bridge keel pod!
    hull_objs.append(make_obj("ForayFin", bm_airfoil_wing((0.0, -10.0, 5.6), 28.0, 2.2, (0.0, -26.0, 18.5), 11.5, 0.9, (1, 0, 0)), mat_red, bevel_w=0.22))
    hull_objs.append(make_obj("VentralPod", bm_box((0.0, 6.0, -6.2), (4.6, 16.0, 2.8)), mat_ti, bevel_w=0.30))
    add_window_row(hull_objs, extra_objs, mat_dark, mat_win, (-3.6, 22.2, -5.8), (3.6, 22.2, -5.8), 6, 0.8, 0.35, 0.6, (0, 1, 0))
    hull_objs.append(make_obj("DorsalBridge", bm_box((0.0, 4.0, 7.6), (4.8, 9.5, 2.2)), mat_dark, bevel_w=0.25))
    add_window_row(hull_objs, extra_objs, mat_dark, mat_win, (-3.8, 13.7, 7.8), (3.8, 13.7, 7.8), 6, 0.9, 0.35, 0.6, (0, 1, 0))
    for sx in (-1.0, 1.0):
        hull_objs.append(make_obj("CrimsonBelt", bm_box((sx * 9.8, -4.0, 0.6), (1.4, 32.0, 2.4)), mat_red, bevel_w=0.20))
        hull_objs.append(make_obj("SideVentBay", bm_box((sx * 10.6, -16.0, 0.4), (0.8, 12.0, 1.8)), mat_dark))
        for ri in range(6):
            hull_objs.append(make_obj("BayRib", bm_box((sx * 11.4, -7.0 - ri * 3.6, 0.4), (0.4, 0.5, 1.9)), mat_ti))
        add_turbolaser_barbette(hull_objs, mat_ti, mat_dark, (sx * 6.8, 16.0, 4.8), 0.95)
        add_ilm_engine_nacelle(hull_objs, extra_objs, mat_ti, mat_ti, mat_dark, mat_eng, (sx * 5.2, -45.5, -0.6), 3.1, 7.5, petals=16)
    add_ilm_engine_nacelle(hull_objs, extra_objs, mat_ti, mat_ti, mat_dark, mat_eng, (0.0, -45.5, 2.8), 3.4, 8.0, petals=16)

    add_capital_ilm_greebles(hull_objs, extra_objs, mat_ti, mat_dark, mat_red, deck_z=5.6, ventral_z=-5.2, y_front=30.0, y_back=-34.0, half_w=8.5, bridge_pos=(0.0, 4.0, 9.8), bridge_span=4.2, scale=0.48, seed=405)
    bake_and_export_glb("foray_cruiser", hull_objs, extra_objs, os.path.join(out_path, "foray_cruiser.glb"), res=res)


def build_inexpugnable_carrier(out_path, res=2048):
    """3951 BBY Republic *Inexpugnable*-class Tactical Command Ring Carrier (`inexpugnable_carrier.glb`)."""
    reset_scene()
    hull_objs, extra_objs = [], []

    mat_rep = make_ilm_bake_material("Inex_White", (0.76, 0.77, 0.80), (0.65, 0.67, 0.71), base_rough=0.36, base_metal=0.34, bevel_rad=0.28, ao_dist=14.0, panel_scale=0.05)
    mat_red = make_ilm_bake_material("Inex_Crimson", (0.54, 0.09, 0.07), (0.42, 0.07, 0.055), base_rough=0.40, base_metal=0.22, bevel_rad=0.22, ao_dist=10.0, panel_scale=0.06)
    mat_ti = make_ilm_bake_material("Inex_Ti", (0.38, 0.41, 0.48), (0.28, 0.31, 0.37), base_rough=0.26, base_metal=0.84, bevel_rad=0.18, ao_dist=9.0, is_greeble=True)
    mat_dark = make_ilm_bake_material("Inex_Dark", (0.14, 0.16, 0.20), (0.10, 0.11, 0.15), base_rough=0.58, base_metal=0.54, bevel_rad=0.16, ao_dist=8.0, is_greeble=True)
    mat_win = make_emissive_material("Emissive_InexWin", (1.0, 0.66, 0.28), 2.8)
    mat_eng = make_emissive_material("Emissive_InexEng", (0.34, 0.82, 1.0), 3.6)

    # Iconic 36-segment armored Republic Command Ring (`R_mid = 66 m`, ring width = 20 m, height = 14 m!)
    segs = 36
    ring_loops = []
    for i in range(segs + 1):
        a = 2.0 * math.pi * (i % segs) / segs
        ca, sa = math.cos(a), math.sin(a)
        r_in, r_out = 54.0, 74.0
        rm = 64.0
        # Slight aft sweep thickening for stern engineering block
        ht = 7.4 + max(0.0, -sa) * 2.2
        ring_loops.append([
            (ca * r_out, sa * r_out,  ht * 0.48),
            (ca * (rm + 7.5), sa * (rm + 7.5),  ht),
            (ca * (rm - 7.5), sa * (rm - 7.5),  ht),
            (ca * r_in,  sa * r_in,   ht * 0.48),
            (ca * r_in,  sa * r_in,  -ht * 0.48),
            (ca * (rm - 7.5), sa * (rm - 7.5), -ht),
            (ca * (rm + 7.5), sa * (rm + 7.5), -ht),
            (ca * r_out, sa * r_out, -ht * 0.48),
        ])
    hull_objs.append(make_obj("CarrierRing", bm_loft_rings(ring_loops, False, False), mat_rep, bevel_w=0.45))

    # Central Transverse Bridge Truss + Spherical Tactical Command Core (`Swiftsure` / `Courageous` signature!)
    hull_objs.append(make_obj("CrossSpoke", bm_box((0.0, 0.0, 0.0), (58.0, 8.8, 5.2)), mat_dark, bevel_w=0.45))
    hull_objs.append(make_obj("ForeAftSpoke", bm_box((0.0, -32.0, 0.0), (11.5, 34.0, 6.2)), mat_ti, bevel_w=0.45))
    hull_objs.append(make_obj("CentralCommandSphere", bm_ellipsoid((0.0, 0.0, 2.0), (17.5, 17.5, 15.5), 36, 18), mat_ti))
    hull_objs.append(make_obj("SphereBelt", bm_cylinder_between((0.0, 0.0, -2.5), (0.0, 0.0, 5.5), 18.8, 18.8, 36), mat_rep, bevel_w=0.35))
    add_window_row(hull_objs, extra_objs, mat_dark, mat_win, (-11.0, 18.8, 2.2), (11.0, 18.8, 2.2), 10, 1.4, 0.5, 0.9, (0, 1, 0))
    # Rear elevated command bridge tower + prow armored ramming bumper
    hull_objs.append(make_obj("AftCommandTower", bm_box((0.0, -64.0, 14.5), (16.5, 11.5, 6.8)), mat_rep, bevel_w=0.45))
    add_window_row(hull_objs, extra_objs, mat_dark, mat_win, (-12.0, -52.2, 16.5), (12.0, -52.2, 16.5), 9, 1.6, 0.45, 0.9, (0, 1, 0))
    hull_objs.append(make_obj("ProwBumper", bm_box((0.0, 68.0, 0.0), (22.0, 9.5, 8.8)), mat_ti, bevel_w=0.55))

    for sx in (-1.0, 1.0):
        # Armored crimson carrier deck flight-bay strips + turbolaser turrets around both ring flanks!
        for ang_deg in (-32, 0, 32):
            a = math.radians(ang_deg)
            rx = sx * math.cos(a) * 64.0
            ry = math.sin(a) * 64.0
            hull_objs.append(make_obj("RedFlightDeck", bm_box((rx, ry, 7.8), (8.2, 12.5, 1.2), rot=(0, 0, -sx * a)), mat_red, bevel_w=0.20))
            add_turbolaser_barbette(hull_objs, mat_ti, mat_dark, (rx * 1.06, ry, 9.2), 1.35)
        # Starfighter launch bay slots along inner ring walls
        hull_objs.append(make_obj("InnerHangar", bm_box((sx * 53.5, 0.0, 0.0), (1.8, 26.0, 3.8)), mat_dark))
        extra_objs.append(make_obj("HangarRunway", bm_box((sx * 52.0, 0.0, -2.2), (0.5, 22.0, 0.6)), mat_win))
        # Quad stern drives (matching `space_combat.rs` bells!)
        add_ilm_engine_nacelle(hull_objs, extra_objs, mat_ti, mat_ti, mat_dark, mat_eng, (sx * 18.0, -84.0, 3.8), 5.6, 14.0, petals=18)
        add_ilm_engine_nacelle(hull_objs, extra_objs, mat_ti, mat_ti, mat_dark, mat_eng, (sx * 9.5, -84.0, -4.6), 4.9, 13.0, petals=18)

    add_capital_ilm_greebles(hull_objs, extra_objs, mat_ti, mat_dark, mat_red, deck_z=7.4, ventral_z=-7.2, y_front=10.0, y_back=-64.0, half_w=16.0, bridge_pos=(0.0, -64.0, 21.3), bridge_span=12.5, scale=0.95, seed=406)
    bake_and_export_glb("inexpugnable_carrier", hull_objs, extra_objs, os.path.join(out_path, "inexpugnable_carrier.glb"), res=res)


def build_republic_battleship(out_path, res=2048):
    """3951 BBY Old Republic *Valor*-Precursor / *Swiftsure*-class Heavy Battleship (`republic_battleship.glb`)."""
    reset_scene()
    hull_objs, extra_objs = [], []

    mat_rep = make_ilm_bake_material("RepBB_White", (0.75, 0.76, 0.79), (0.64, 0.66, 0.70), base_rough=0.36, base_metal=0.34, bevel_rad=0.32, ao_dist=16.0, panel_scale=0.045)
    mat_red = make_ilm_bake_material("RepBB_Crimson", (0.54, 0.09, 0.07), (0.42, 0.07, 0.055), base_rough=0.40, base_metal=0.22, bevel_rad=0.24, ao_dist=12.0, panel_scale=0.055)
    mat_ti = make_ilm_bake_material("RepBB_Ti", (0.38, 0.42, 0.48), (0.28, 0.31, 0.37), base_rough=0.26, base_metal=0.84, bevel_rad=0.20, ao_dist=10.0, is_greeble=True)
    mat_dark = make_ilm_bake_material("RepBB_Dark", (0.14, 0.16, 0.20), (0.10, 0.11, 0.15), base_rough=0.58, base_metal=0.54, bevel_rad=0.18, ao_dist=10.0, is_greeble=True)
    mat_win = make_emissive_material("Emissive_BBWin", (1.0, 0.68, 0.28), 2.8)
    mat_eng = make_emissive_material("Emissive_BBEng", (0.34, 0.82, 1.0), 3.8)

    # Colossal armored central main battle-hull + iconic twin Republic forward hangar prongs!
    main_r = [
        ring_xz_at_y(0.0, 0.0,   42.0, 32.0, 13.5, 11.5, 0.72, 0.74),
        ring_xz_at_y(0.0, 0.5,  -12.0, 44.0, 16.5, 13.5, 0.74, 0.76),
        ring_xz_at_y(0.0, 0.5,  -68.0, 38.0, 15.2, 12.6, 0.76, 0.78),
        ring_xz_at_y(0.0, 0.0,  -98.0, 28.0, 12.4, 10.6, 0.80, 0.82),
    ]
    hull_objs.append(make_obj("BattleshipCore", bm_loft_rings(main_r, True, True), mat_rep, bevel_w=0.68))

    # Central Recessed Dreadnought Starfighter Launch Canyon & Twin Armored Bridge Citadel Towers!
    hull_objs.append(make_obj("CenterCanyonFloor", bm_box((0.0, 68.0, -3.5), (10.5, 36.0, 3.8)), mat_dark, bevel_w=0.35))
    extra_objs.append(make_obj("CanyonRunway", bm_box((0.0, 68.0, 0.6), (3.4, 32.0, 0.4)), mat_win))
    hull_objs.append(make_obj("DorsalCitadel", bm_box((0.0, -36.0, 19.5), (18.5, 38.0, 5.2)), mat_rep, bevel_w=0.55))
    hull_objs.append(make_obj("BridgePylon", bm_box((0.0, -48.0, 29.0), (10.5, 14.0, 6.2)), mat_dark, bevel_w=0.40))
    hull_objs.append(make_obj("BridgeDeck", bm_box((0.0, -48.0, 37.5), (21.5, 10.5, 3.8)), mat_rep, bevel_w=0.45))
    add_window_row(hull_objs, extra_objs, mat_dark, mat_win, (-16.5, -37.2, 37.8), (16.5, -37.2, 37.8), 12, 1.8, 0.5, 1.0, (0, 1, 0))
    hull_objs.append(make_obj("ShieldDomeMain", bm_ellipsoid((0.0, -6.0, 21.0), (10.5, 10.5, 9.2), 32, 14, half_top=True), mat_ti))

    for sx in (-1.0, 1.0):
        # Twin monumental forward Republic battleship prongs flanking the central hangar canyon!
        prong = [
            ring_xz_at_y(sx * 16.5, 0.0, 114.0,  6.2,  8.5,  7.5, 0.64, 0.68),
            ring_xz_at_y(sx * 19.5, 0.2,  82.0, 11.5, 11.2,  9.8, 0.68, 0.72),
            ring_xz_at_y(sx * 22.5, 0.4,  38.0, 14.8, 13.0, 11.2, 0.72, 0.74),
        ]
        hull_objs.append(make_obj("BowProng", bm_loft_rings(prong, True, True), mat_rep, bevel_w=0.55))
        hull_objs.append(make_obj("ProngCrimson", bm_box((sx * 19.5, 76.0, 11.5), (6.4, 28.0, 1.4)), mat_red, bevel_w=0.22))
        hull_objs.append(make_obj("BroadsideArmor", bm_box((sx * 41.0, -24.0, 4.0), (4.8, 42.0, 6.2)), mat_red, bevel_w=0.42))
        add_window_row(hull_objs, extra_objs, mat_dark, mat_win, (sx * 45.8, 12.0, 4.5), (sx * 45.8, -58.0, 4.5), 14, 0.5, 3.0, 0.9, (sx, 0, 0))
        for ty in (84.0, 46.0, 4.0, -34.0):
            add_turbolaser_barbette(hull_objs, mat_ti, mat_dark, (sx * (20.0 if ty > 30 else 32.0), ty, 14.2), 1.65)
        add_ilm_engine_nacelle(hull_objs, extra_objs, mat_ti, mat_ti, mat_dark, mat_eng, (sx * 21.0, -101.0, 4.2), 6.0, 15.0, petals=18)
        add_ilm_engine_nacelle(hull_objs, extra_objs, mat_ti, mat_ti, mat_dark, mat_eng, (sx * 12.0, -101.0, -4.5), 5.2, 14.0, petals=18)
    add_ilm_engine_nacelle(hull_objs, extra_objs, mat_ti, mat_ti, mat_dark, mat_eng, (0.0, -101.0, 4.5), 6.4, 16.0, petals=18)
    add_ilm_engine_nacelle(hull_objs, extra_objs, mat_ti, mat_ti, mat_dark, mat_eng, (0.0, -101.0, -4.5), 5.6, 15.0, petals=18)

    add_capital_ilm_greebles(hull_objs, extra_objs, mat_ti, mat_dark, mat_red, deck_z=16.2, ventral_z=-13.6, y_front=38.0, y_back=-82.0, half_w=34.0, bridge_pos=(0.0, -48.0, 41.3), bridge_span=16.0, scale=1.18, seed=407)
    bake_and_export_glb("republic_battleship", hull_objs, extra_objs, os.path.join(out_path, "republic_battleship.glb"), res=res)


# ================================================================================================
# MANDALORIAN NEO-CRUSADER ARMADA (DXUN / CLAN ORDO — 4 VESSELS!)
# ================================================================================================

def build_mando_davaab(out_path, res=2048):
    """3951 BBY Mandalorian *Davaab*-type Neo-Crusader Starfighter (`mando_davaab.glb`)."""
    reset_scene()
    hull_objs, extra_objs = [], []

    mat_beskar = make_ilm_bake_material("Mando_Beskar", (0.34, 0.37, 0.42), (0.26, 0.28, 0.33), base_rough=0.28, base_metal=0.78, bevel_rad=0.022, ao_dist=1.2, panel_scale=0.95)
    mat_red = make_ilm_bake_material("Mando_ClanRed", (0.50, 0.08, 0.06), (0.38, 0.06, 0.05), base_rough=0.38, base_metal=0.26, bevel_rad=0.018, ao_dist=1.0, panel_scale=1.0, paint_chip_amt=0.65)
    mat_gold = make_ilm_bake_material("Mando_NeoGold", (0.68, 0.48, 0.14), (0.54, 0.38, 0.10), base_rough=0.26, base_metal=0.82, bevel_rad=0.015, ao_dist=0.9, panel_scale=1.1)
    mat_ti = make_ilm_bake_material("Mando_Ti", (0.30, 0.33, 0.38), (0.22, 0.24, 0.29), base_rough=0.24, base_metal=0.88, bevel_rad=0.014, ao_dist=0.9, is_greeble=True)
    mat_dark = make_ilm_bake_material("Mando_Dark", (0.10, 0.11, 0.14), (0.07, 0.08, 0.10), base_rough=0.56, base_metal=0.56, bevel_rad=0.014, ao_dist=0.8, is_greeble=True)
    mat_glass = make_glass_material("CanopyGlass")
    mat_eng = make_emissive_material("Emissive_MandoEng", (1.0, 0.46, 0.10), 3.8)
    mat_gun = make_emissive_material("Emissive_MandoGun", (1.0, 0.62, 0.12), 3.4)
    mat_hud = make_emissive_material("Emissive_CockpitDim", (1.0, 0.26, 0.10), 1.9)

    # Brutalist angular Mandalorian cockpit wedge + armored dorsal ridge
    core = [
        ring_xz_at_y(0.0, -0.05,  4.85, 0.56, 0.42, 0.32, 0.54, 0.76),
        ring_xz_at_y(0.0,  0.04,  1.65, 1.38, 0.86, 0.64, 0.58, 0.78),
        ring_xz_at_y(0.0,  0.06, -2.15, 1.62, 0.94, 0.70, 0.62, 0.80),
        ring_xz_at_y(0.0,  0.02, -4.85, 1.24, 0.72, 0.56, 0.66, 0.82),
    ]
    hull_objs.append(make_obj("DavaabCore", bm_loft_rings(core, True, True), mat_beskar, bevel_w=0.04))
    add_canopy_with_interior(hull_objs, extra_objs, mat_ti, mat_dark, mat_glass, mat_hud, (0.0, 1.15, 0.82), (0.74, 1.68, 0.46))
    # Iconic Mandalorian T-visor forehead armor plate!
    hull_objs.append(make_obj("TVisorBrow", bm_box((0.0, 2.75, 0.82), (0.72, 0.24, 0.10)), mat_red, bevel_w=0.02))
    hull_objs.append(make_obj("DorsalRidge", bm_box((0.0, -2.45, 1.02), (0.34, 1.85, 0.24)), mat_gold, bevel_w=0.025))

    for sx in (-1.0, 1.0):
        # Iconic forward-swept razor-pincer Neo-Crusader wings!
        hull_objs.append(make_obj("MainWing", bm_airfoil_wing((sx * 1.48, -1.35, 0.08), 4.25, 0.42, (sx * 4.85, 1.45, 0.24), 2.85, 0.26), mat_beskar, bevel_w=0.025))
        hull_objs.append(make_obj("PincerTip", bm_airfoil_wing((sx * 4.65, 1.55, 0.24), 2.75, 0.26, (sx * 3.85, 5.45, -0.04), 0.72, 0.14), mat_red, bevel_w=0.02))
        hull_objs.append(make_obj("WingGoldBand", bm_box((sx * 3.15, 0.05, 0.34), (0.92, 1.25, 0.06)), mat_gold, bevel_w=0.012))
        # Outward canted dual tail stabilizers
        hull_objs.append(make_obj("TailFin", bm_airfoil_wing((sx * 1.35, -3.25, 0.45), 2.65, 0.22, (sx * 2.45, -4.65, 2.15), 1.15, 0.12, (1, 0, 0)), mat_red, bevel_w=0.018))
        add_laser_cannon(hull_objs, extra_objs, mat_ti, mat_dark, mat_gun, (sx * 4.65, 2.45, 0.22), 2.85, 0.10)
        add_laser_cannon(hull_objs, extra_objs, mat_ti, mat_dark, mat_gun, (sx * 1.25, 3.65, -0.35), 2.15, 0.085)
        add_ilm_engine_nacelle(hull_objs, extra_objs, mat_ti, mat_ti, mat_dark, mat_eng, (sx * 0.85, -5.05, 0.02), 0.62, 1.28, petals=14)

    add_fighter_ilm_detail(hull_objs, extra_objs, mat_ti, mat_dark, mat_gold, fuse_w=1.48, dorsal_z=0.92, ventral_z=-0.68, y_louver=-2.55, pylon_x=2.75, pylon_y=-0.25, pylon_z=-0.12, wingtip_x=4.85, wingtip_y=1.45, wingtip_z=0.24, scale=1.05, seed=408)
    bake_and_export_glb("mando_davaab", hull_objs, extra_objs, os.path.join(out_path, "mando_davaab.glb"), res=res)


def build_mando_basilisk(out_path, res=2048):
    """3951 BBY Iconic Mandalorian *Basilisk* Space-Capable War Droid (`mando_basilisk.glb`)."""
    reset_scene()
    hull_objs, extra_objs = [], []

    mat_iron = make_ilm_bake_material("Bas_Beskar", (0.28, 0.30, 0.35), (0.20, 0.22, 0.27), base_rough=0.30, base_metal=0.82, bevel_rad=0.028, ao_dist=1.4, panel_scale=0.85)
    mat_bronze = make_ilm_bake_material("Bas_Bronze", (0.62, 0.42, 0.16), (0.48, 0.32, 0.12), base_rough=0.28, base_metal=0.84, bevel_rad=0.02, ao_dist=1.1, panel_scale=1.1)
    mat_red = make_ilm_bake_material("Bas_Crimson", (0.48, 0.07, 0.06), (0.36, 0.05, 0.045), base_rough=0.38, base_metal=0.26, bevel_rad=0.02, ao_dist=1.0, panel_scale=1.0)
    mat_dark = make_ilm_bake_material("Bas_Dark", (0.10, 0.11, 0.13), (0.07, 0.08, 0.10), base_rough=0.56, base_metal=0.58, bevel_rad=0.016, ao_dist=0.9, is_greeble=True)
    mat_eye = make_emissive_material("Emissive_BasEye", (1.0, 0.12, 0.08), 3.8)
    mat_eng = make_emissive_material("Emissive_BasEng", (1.0, 0.42, 0.08), 4.0)
    mat_gun = make_emissive_material("Emissive_BasGun", (1.0, 0.64, 0.14), 3.4)

    # Armored mechanical war-beast torso + curved neck/snout skull + armored rider saddle!
    torso = [
        ring_xz_at_y(0.0,  0.42,  4.85, 0.72, 0.65, 0.48, 0.56, 0.72),
        ring_xz_at_y(0.0,  0.22,  2.35, 1.48, 1.15, 0.88, 0.62, 0.74),
        ring_xz_at_y(0.0,  0.04, -0.85, 1.88, 1.32, 1.05, 0.64, 0.76),
        ring_xz_at_y(0.0, -0.08, -3.65, 1.45, 1.04, 0.86, 0.68, 0.78),
        ring_xz_at_y(0.0, -0.15, -5.45, 0.92, 0.68, 0.58, 0.72, 0.80),
    ]
    hull_objs.append(make_obj("BasiliskTorso", bm_loft_rings(torso, True, True), mat_iron, bevel_w=0.05))
    # Fierce Armored War-Beast Head & Glowing Crimson Optical Photoreceptors!
    hull_objs.append(make_obj("BeastHead", bm_box((0.0, 5.45, 0.62), (0.86, 1.25, 0.58)), mat_bronze, bevel_w=0.08))
    hull_objs.append(make_obj("HeadCrest", bm_box((0.0, 4.95, 1.28), (0.28, 1.15, 0.24)), mat_red, bevel_w=0.03))
    for sx in (-1.0, 1.0):
        extra_objs.append(make_obj("OpticEye", bm_box((sx * 0.56, 6.62, 0.72), (0.22, 0.08, 0.10)), mat_eye))
        # Articulated Razor Pincer Mandibles!
        hull_objs.append(make_obj("JawPincer", bm_cylinder_between((sx * 0.62, 5.95, 0.18), (sx * 0.38, 7.65, 0.05), 0.24, 0.08, 10), mat_iron))
        # Wide Serrated Mechanical Raptor Wings + Heavy Shockwave Pulse Cannons!
        hull_objs.append(make_obj("RaptorWingIn", bm_airfoil_wing((sx * 1.65, 0.45, 0.52), 3.65, 0.48, (sx * 4.45, -0.85, 1.35), 2.55, 0.30, (-sx * 0.18, 0, 0.98)), mat_iron, bevel_w=0.03))
        hull_objs.append(make_obj("RaptorWingOut", bm_airfoil_wing((sx * 4.35, -0.85, 1.35), 2.55, 0.30, (sx * 6.95, -2.95, 0.15), 1.35, 0.16, (sx * 0.38, 0, 0.92)), mat_red, bevel_w=0.025))
        hull_objs.append(make_obj("WingBronzeRib", bm_box((sx * 3.15, -0.15, 1.12), (1.35, 0.42, 0.14)), mat_bronze, bevel_w=0.02))
        # Heavy Underslung Articulated Mechanical Raptor Claws!
        hull_objs.append(make_obj("ClawThigh", bm_cylinder_between((sx * 1.45, 1.25, -0.78), (sx * 2.15, 2.45, -1.65), 0.34, 0.26, 12), mat_dark))
        hull_objs.append(make_obj("ClawFore", bm_cylinder_between((sx * 2.15, 2.45, -1.65), (sx * 1.95, 4.15, -1.95), 0.24, 0.14, 10), mat_bronze))
        for ci in (-0.18, 0.0, 0.18):
            hull_objs.append(make_obj("Talon", bm_cylinder_between((sx * 1.95 + ci, 4.05, -1.95), (sx * 1.95 + ci * 1.4, 5.15, -2.25), 0.10, 0.02, 8), mat_iron))
        # Twin dorsal shockwave pulse cannons + twin oversized roar thrusters!
        add_laser_cannon(hull_objs, extra_objs, mat_iron, mat_dark, mat_gun, (sx * 2.05, 1.35, 1.18), 3.45, 0.13)
        add_ilm_engine_nacelle(hull_objs, extra_objs, mat_iron, mat_bronze, mat_dark, mat_eng, (sx * 1.12, -5.55, -0.12), 0.78, 1.65, petals=14)
    # Armored saddle cockpit bay + serrated dorsal tail fin
    hull_objs.append(make_obj("RiderSaddle", bm_box((0.0, 0.55, 1.52), (0.88, 1.45, 0.38)), mat_dark, bevel_w=0.05))
    hull_objs.append(make_obj("TailSpine", bm_airfoil_wing((0.0, -3.25, 0.75), 3.45, 0.34, (0.0, -5.85, 2.65), 1.35, 0.14, (1, 0, 0)), mat_bronze, bevel_w=0.02))

    add_fighter_ilm_detail(hull_objs, extra_objs, mat_bronze, mat_dark, mat_red, fuse_w=1.72, dorsal_z=1.30, ventral_z=-1.02, y_louver=-2.15, pylon_x=3.15, pylon_y=-0.65, pylon_z=0.55, wingtip_x=6.95, wingtip_y=-2.95, wingtip_z=0.15, scale=1.12, seed=409)
    bake_and_export_glb("mando_basilisk", hull_objs, extra_objs, os.path.join(out_path, "mando_basilisk.glb"), res=res)


def build_mando_jehaveyir(out_path, res=2048):
    """3951 BBY Mandalorian *Jehavey'ir*-type Assault Frigate (`mando_jehaveyir.glb`)."""
    reset_scene()
    hull_objs, extra_objs = [], []

    mat_beskar = make_ilm_bake_material("Jeh_Beskar", (0.30, 0.33, 0.38), (0.22, 0.25, 0.30), base_rough=0.34, base_metal=0.76, bevel_rad=0.22, ao_dist=10.0, panel_scale=0.085)
    mat_red = make_ilm_bake_material("Jeh_Red", (0.50, 0.08, 0.06), (0.38, 0.06, 0.05), base_rough=0.40, base_metal=0.24, bevel_rad=0.18, ao_dist=8.0, panel_scale=0.10)
    mat_gold = make_ilm_bake_material("Jeh_Bronze", (0.64, 0.44, 0.14), (0.50, 0.34, 0.10), base_rough=0.28, base_metal=0.84, bevel_rad=0.14, ao_dist=7.0, panel_scale=0.12)
    mat_dark = make_ilm_bake_material("Jeh_Dark", (0.12, 0.13, 0.16), (0.08, 0.09, 0.12), base_rough=0.58, base_metal=0.56, bevel_rad=0.14, ao_dist=6.0, is_greeble=True)
    mat_win = make_emissive_material("Emissive_MandoWin", (1.0, 0.56, 0.16), 3.0)
    mat_eng = make_emissive_material("Emissive_JehEng", (1.0, 0.42, 0.10), 3.8)

    # Brutalist slab-sided Mandalorian assault prow & heavy armored midship!
    rings = [
        ring_xz_at_y(0.0, 0.0,  52.0,  6.5, 5.2, 4.8, 0.62, 0.70),
        ring_xz_at_y(0.0, 0.5,  28.0, 14.5, 8.4, 7.2, 0.68, 0.74),
        ring_xz_at_y(0.0, 0.8,  -6.0, 19.2, 9.8, 8.2, 0.72, 0.76),
        ring_xz_at_y(0.0, 0.4, -38.0, 17.5, 9.0, 7.6, 0.74, 0.78),
        ring_xz_at_y(0.0, 0.0, -52.0, 13.8, 7.6, 6.4, 0.78, 0.80),
    ]
    hull_objs.append(make_obj("JehHull", bm_loft_rings(rings, True, True), mat_beskar, bevel_w=0.45))
    # Heavy slab command bunker + twin armored war-crests
    hull_objs.append(make_obj("CmdBunker", bm_box((0.0, -14.0, 13.2), (10.5, 22.0, 4.2)), mat_beskar, bevel_w=0.40))
    hull_objs.append(make_obj("BunkerCap", bm_box((0.0, -18.0, 18.2), (7.8, 12.0, 2.4)), mat_red, bevel_w=0.28))
    add_window_row(hull_objs, extra_objs, mat_dark, mat_win, (-6.2, -5.8, 18.0), (6.2, -5.8, 18.0), 7, 1.2, 0.4, 0.75, (0, 1, 0))
    for sx in (-1.0, 1.0):
        # Twin heavy prow battering rams / shock-cannons!
        hull_objs.append(make_obj("ProwRam", bm_box((sx * 7.8, 44.0, 0.0), (3.2, 16.0, 3.8)), mat_red, bevel_w=0.30))
        hull_objs.append(make_obj("RamCannon", bm_cylinder_between((sx * 7.8, 56.0, 0.0), (sx * 7.8, 66.0, 0.0), 1.35, 0.95, 16), mat_dark))
        hull_objs.append(make_obj("ClanStripe", bm_box((sx * 16.5, -8.0, 7.4), (2.8, 26.0, 1.2)), mat_gold, bevel_w=0.18))
        hull_objs.append(make_obj("DropBay", bm_box((sx * 19.2, -4.0, -1.0), (1.8, 18.0, 3.2)), mat_dark))
        add_turbolaser_barbette(hull_objs, mat_gold, mat_dark, (sx * 12.5, 16.0, 8.8), 1.25)
        add_turbolaser_barbette(hull_objs, mat_gold, mat_dark, (sx * 13.5, -24.0, 9.6), 1.20)
        add_ilm_engine_nacelle(hull_objs, extra_objs, mat_beskar, mat_gold, mat_dark, mat_eng, (sx * 9.2, -54.0, 2.2), 3.8, 9.5, petals=16)
        add_ilm_engine_nacelle(hull_objs, extra_objs, mat_beskar, mat_gold, mat_dark, mat_eng, (sx * 6.4, -54.0, -3.4), 3.2, 9.0, petals=16)

    add_capital_ilm_greebles(hull_objs, extra_objs, mat_gold, mat_dark, mat_red, deck_z=9.6, ventral_z=-8.2, y_front=34.0, y_back=-40.0, half_w=15.0, bridge_pos=(0.0, -18.0, 20.6), bridge_span=6.5, scale=0.68, seed=410)
    bake_and_export_glb("mando_jehaveyir", hull_objs, extra_objs, os.path.join(out_path, "mando_jehaveyir.glb"), res=res)


def build_mando_kandosii(out_path, res=2048):
    """3951 BBY Iconic Asymmetric Mandalorian *Kandosii*-type Dreadnought (`mando_kandosii.glb`)."""
    reset_scene()
    hull_objs, extra_objs = [], []

    mat_iron = make_ilm_bake_material("Kand_Beskar", (0.28, 0.30, 0.35), (0.20, 0.22, 0.27), base_rough=0.36, base_metal=0.76, bevel_rad=0.36, ao_dist=18.0, panel_scale=0.042)
    mat_red = make_ilm_bake_material("Kand_Crimson", (0.50, 0.08, 0.06), (0.38, 0.06, 0.05), base_rough=0.40, base_metal=0.26, bevel_rad=0.28, ao_dist=14.0, panel_scale=0.055)
    mat_bronze = make_ilm_bake_material("Kand_Bronze", (0.64, 0.44, 0.14), (0.48, 0.34, 0.10), base_rough=0.28, base_metal=0.84, bevel_rad=0.22, ao_dist=12.0, panel_scale=0.06)
    mat_dark = make_ilm_bake_material("Kand_Dark", (0.11, 0.12, 0.15), (0.08, 0.09, 0.11), base_rough=0.58, base_metal=0.56, bevel_rad=0.20, ao_dist=10.0, is_greeble=True)
    mat_win = make_emissive_material("Emissive_KandWin", (1.0, 0.56, 0.14), 3.2)
    mat_eng = make_emissive_material("Emissive_KandEng", (1.0, 0.40, 0.08), 4.0)

    # Massive slab-sided brutalist Mandalorian dreadnought hull (+Y = +116 prow -> -Y = -104 stern)
    rings = [
        ring_xz_at_y(0.0, -2.0,  116.0, 14.0, 12.5, 11.0, 0.72, 0.76),
        ring_xz_at_y(0.0,  0.0,   72.0, 28.5, 18.0, 15.5, 0.74, 0.78),
        ring_xz_at_y(0.0,  1.0,   12.0, 39.5, 22.0, 18.5, 0.76, 0.80),
        ring_xz_at_y(0.0,  1.0,  -52.0, 42.5, 21.5, 17.8, 0.76, 0.80),
        ring_xz_at_y(0.0,  0.0,  -98.0, 32.0, 17.5, 14.5, 0.80, 0.82),
    ]
    hull_objs.append(make_obj("KandosiiHull", bm_loft_rings(rings, True, True), mat_iron, bevel_w=0.80))

    # Iconic ASYMMETRIC Offset Starboard High Citadel Tower + Towering Port Sensor Fortress!
    hull_objs.append(make_obj("DorsalFortress", bm_box((4.0, -24.0, 25.0), (24.0, 56.0, 6.2)), mat_iron, bevel_w=0.60))
    hull_objs.append(make_obj("OffsetCitadelBase", bm_box((18.0, -36.0, 36.0), (14.0, 26.0, 7.5)), mat_red, bevel_w=0.50))
    hull_objs.append(make_obj("OffsetCitadelCrown", bm_box((18.0, -34.0, 46.5), (16.5, 16.0, 4.6)), mat_iron, bevel_w=0.45))
    add_window_row(hull_objs, extra_objs, mat_dark, mat_win, (5.5, -17.6, 46.8), (30.5, -17.6, 46.8), 11, 1.8, 0.5, 1.1, (0, 1, 0))
    # Heavy Port Basilisk Launch-Bay Superstructure Wing (asymmetric balance!)
    hull_objs.append(make_obj("PortHangarWing", bm_box((-34.0, 8.0, 2.0), (14.5, 42.0, 11.5)), mat_iron, bevel_w=0.60))
    hull_objs.append(make_obj("PortHangarCavity", bm_box((-34.0, 50.2, 2.0), (10.5, 2.2, 6.2)), mat_dark))
    extra_objs.append(make_obj("PortBayGlow", bm_box((-34.0, 51.8, -1.5), (9.2, 0.5, 1.4)), mat_win))
    # Tapered Armored Mandalorian War-Prow Wedge + Dual Heavy Siege Cannons + Crimson Neo-Crusader War-Stripes!
    prow_r = [
        ring_xz_at_y(0.0, -1.8, 130.0,  7.5,  6.2,  5.6, 0.56, 0.64),
        ring_xz_at_y(0.0, -2.0, 114.0, 15.2, 12.2, 10.6, 0.68, 0.74),
    ]
    hull_objs.append(make_obj("ProwJaw", bm_loft_rings(prow_r, True, True), mat_bronze, bevel_w=0.60))
    for sx in (-1.0, 1.0):
        hull_objs.append(make_obj("ProwSiegeGun", bm_cylinder_between((sx * 6.4, 124.0, 2.2), (sx * 6.4, 138.0, 2.2), 1.45, 0.92, 14), mat_dark))
    add_window_row(hull_objs, extra_objs, mat_dark, mat_win, (-9.0, 121.0, 5.2), (9.0, 121.0, 5.2), 8, 1.5, 0.8, 1.0, (0, 1, 0))
    for gy in (52.0, 24.0, -4.0, -32.0, -64.0):
        hull_objs.append(make_obj("ArmorRibBand", bm_box((0.0, gy, 21.8 if gy < 30 else 18.2), (34.0 if gy < 30 else 26.0, 3.2, 2.4)), mat_bronze if gy > 0 else mat_red, bevel_w=0.35))

    for sx in (-1.0, 1.0):
        add_window_row(hull_objs, extra_objs, mat_dark, mat_win, (sx * 41.5, 36.0, 6.0), (sx * 41.5, -66.0, 6.0), 15, 0.6, 3.2, 1.0, (sx, 0, 0))
        for ty in (66.0, 22.0, -22.0, -62.0):
            add_turbolaser_barbette(hull_objs, mat_bronze, mat_dark, (sx * 24.0, ty, 22.8), 1.85)
        add_ilm_engine_nacelle(hull_objs, extra_objs, mat_iron, mat_bronze, mat_dark, mat_eng, (sx * 22.5, -102.0, 4.5), 7.2, 18.0, petals=18)
        add_ilm_engine_nacelle(hull_objs, extra_objs, mat_iron, mat_bronze, mat_dark, mat_eng, (sx * 12.0, -102.0, -6.5), 6.2, 16.5, petals=18)
    add_ilm_engine_nacelle(hull_objs, extra_objs, mat_iron, mat_bronze, mat_dark, mat_eng, (0.0, -102.0, 6.0), 7.8, 19.0, petals=18)

    add_capital_ilm_greebles(hull_objs, extra_objs, mat_bronze, mat_dark, mat_red, deck_z=21.8, ventral_z=-18.4, y_front=84.0, y_back=-78.0, half_w=34.0, bridge_pos=(18.0, -34.0, 51.1), bridge_span=13.0, scale=1.22, seed=411)
    bake_and_export_glb("mando_kandosii", hull_objs, extra_objs, os.path.join(out_path, "mando_kandosii.glb"), res=res)


# ================================================================================================
# HUTT CARTEL FLEET (NAL HUTTA / NAR SHADDAA — 3 VESSELS!)
# ================================================================================================

def build_hutt_fighter(out_path, res=2048):
    """3951 BBY Hutt Cartel *Vaksai* / *Kossak*-era Heavy Interceptor (`hutt_fighter.glb`)."""
    reset_scene()
    hull_objs, extra_objs = [], []

    mat_bronze = make_ilm_bake_material("Hutt_Bronze", (0.62, 0.44, 0.18), (0.50, 0.35, 0.14), base_rough=0.28, base_metal=0.78, bevel_rad=0.022, ao_dist=1.2, panel_scale=0.95)
    mat_jade = make_ilm_bake_material("Hutt_Jade", (0.16, 0.40, 0.24), (0.11, 0.30, 0.18), base_rough=0.34, base_metal=0.38, bevel_rad=0.02, ao_dist=1.0, panel_scale=1.0)
    mat_gold = make_ilm_bake_material("Hutt_Gold", (0.78, 0.60, 0.20), (0.66, 0.48, 0.14), base_rough=0.20, base_metal=0.92, bevel_rad=0.015, ao_dist=0.9, panel_scale=1.2)
    mat_dark = make_ilm_bake_material("Hutt_Dark", (0.12, 0.12, 0.11), (0.08, 0.08, 0.08), base_rough=0.54, base_metal=0.56, bevel_rad=0.014, ao_dist=0.8, is_greeble=True)
    mat_glass = make_glass_material("CanopyGlass")
    mat_eng = make_emissive_material("Emissive_HuttEng", (0.28, 1.0, 0.42), 3.8)
    mat_gun = make_emissive_material("Emissive_HuttGun", (0.36, 1.0, 0.22), 3.4)
    mat_hud = make_emissive_material("Emissive_CockpitDim", (0.26, 1.0, 0.45), 1.8)

    # Curvaceous bulbous Hutt bronze-jade fuselage + twin swept wing-pod nacelles!
    core = [
        ring_ellipse_at_y(0.0, -0.05,  5.65, 0.34, 0.26, 32, 2.0),
        ring_ellipse_at_y(0.0,  0.04,  2.85, 1.05, 0.72, 32, 2.2),
        ring_ellipse_at_y(0.0,  0.08, -0.85, 1.38, 0.92, 32, 2.2),
        ring_ellipse_at_y(0.0,  0.04, -3.95, 1.15, 0.76, 32, 2.0),
        ring_ellipse_at_y(0.0,  0.00, -5.05, 0.72, 0.52, 32, 2.0),
    ]
    hull_objs.append(make_obj("HuttCore", bm_loft_rings(core, True, True), mat_jade, bevel_w=0.03))
    add_canopy_with_interior(hull_objs, extra_objs, mat_gold, mat_dark, mat_glass, mat_hud, (0.0, 1.25, 0.74), (0.72, 1.65, 0.46))
    hull_objs.append(make_obj("DorsalCrest", bm_airfoil_wing((0.0, -1.95, 0.92), 3.45, 0.26, (0.0, -4.15, 2.35), 1.45, 0.12, (1, 0, 0)), mat_gold, bevel_w=0.018))

    for sx in (-1.0, 1.0):
        # Swept curved Hutt Cartel bronze wing-blades with ornate outboard weapon pods!
        hull_objs.append(make_obj("CartelWing", bm_airfoil_wing((sx * 1.25, -0.45, 0.06), 4.15, 0.44, (sx * 4.95, -2.25, -0.35), 2.35, 0.24, (sx * 0.10, 0, 0.99)), mat_bronze, bevel_w=0.025))
        hull_objs.append(make_obj("WingTrim", bm_box((sx * 3.05, -1.25, 0.14), (0.95, 1.25, 0.08)), mat_gold, bevel_w=0.015))
        pod = [
            ring_ellipse_at_y(sx * 4.95, -0.35,  1.85, 0.42, 0.42, 24),
            ring_ellipse_at_y(sx * 4.95, -0.35, -0.85, 0.68, 0.68, 24),
            ring_ellipse_at_y(sx * 4.95, -0.35, -3.55, 0.56, 0.56, 24),
        ]
        hull_objs.append(make_obj("WingPod", bm_loft_rings(pod, True, True), mat_jade, bevel_w=0.02))
        add_laser_cannon(hull_objs, extra_objs, mat_gold, mat_dark, mat_gun, (sx * 4.95, 1.85, -0.35), 2.45, 0.095)
        add_ilm_engine_nacelle(hull_objs, extra_objs, mat_bronze, mat_gold, mat_dark, mat_eng, (sx * 0.72, -5.15, 0.04), 0.58, 1.22, petals=14)
        add_ilm_engine_nacelle(hull_objs, extra_objs, mat_jade, mat_gold, mat_dark, mat_eng, (sx * 4.95, -3.65, -0.35), 0.46, 0.95, petals=12)

    add_fighter_ilm_detail(hull_objs, extra_objs, mat_gold, mat_dark, mat_bronze, fuse_w=1.28, dorsal_z=0.90, ventral_z=-0.76, y_louver=-2.15, pylon_x=2.75, pylon_y=-1.25, pylon_z=-0.28, wingtip_x=5.02, wingtip_y=-2.25, wingtip_z=-0.35, scale=1.0, seed=412)
    bake_and_export_glb("hutt_fighter", hull_objs, extra_objs, os.path.join(out_path, "hutt_fighter.glb"), res=res)


def build_hutt_yacht(out_path, res=2048):
    """3951 BBY Hutt Cartel *Minstrel*-class Gilded Luxury Space Yacht (`hutt_yacht.glb`)."""
    reset_scene()
    hull_objs, extra_objs = [], []

    mat_gold = make_ilm_bake_material("HY_Gold", (0.76, 0.58, 0.20), (0.64, 0.46, 0.14), base_rough=0.22, base_metal=0.90, bevel_rad=0.14, ao_dist=6.0, panel_scale=0.14)
    mat_ivory = make_ilm_bake_material("HY_Ivory", (0.80, 0.74, 0.60), (0.70, 0.64, 0.52), base_rough=0.32, base_metal=0.24, bevel_rad=0.16, ao_dist=7.0, panel_scale=0.12)
    mat_bronze = make_ilm_bake_material("HY_Bronze", (0.48, 0.30, 0.12), (0.38, 0.23, 0.09), base_rough=0.34, base_metal=0.76, bevel_rad=0.12, ao_dist=6.0, panel_scale=0.16)
    mat_dark = make_ilm_bake_material("HY_Dark", (0.14, 0.12, 0.10), (0.09, 0.08, 0.07), base_rough=0.52, base_metal=0.52, bevel_rad=0.10, ao_dist=5.0, is_greeble=True)
    mat_glass = make_glass_material("CanopyGlass")
    mat_win = make_emissive_material("Emissive_BallroomGold", (1.0, 0.72, 0.24), 3.0)
    mat_eng = make_emissive_material("Emissive_HYEng", (0.30, 1.0, 0.48), 3.6)

    # Opulent sweeping curved luxury yacht hull (`+Y = +38` prow -> `-Y = -36` stern)
    hull_r = [
        ring_ellipse_at_y(0.0,  0.4,  38.0,  2.2, 1.8, 36, 2.0),
        ring_ellipse_at_y(0.0,  0.6,  24.0,  8.6, 4.8, 36, 2.2),
        ring_ellipse_at_y(0.0,  0.8,   4.0, 14.2, 6.8, 36, 2.2),
        ring_ellipse_at_y(0.0,  0.4, -18.0, 13.5, 6.4, 36, 2.2),
        ring_ellipse_at_y(0.0,  0.0, -34.0,  9.2, 4.8, 36, 2.0),
    ]
    hull_objs.append(make_obj("YachtHull", bm_loft_rings(hull_r, True, True), mat_ivory, bevel_w=0.25))

    # Multi-Tiered Gilded Ballroom Pavilion + Panoramic Smoked-Glass Observation Dome!
    hull_objs.append(make_obj("GoldPavilion", bm_ellipsoid((0.0, 2.0, 5.4), (9.8, 17.5, 4.6), 36, 14, half_top=True), mat_gold))
    extra_objs.append(make_obj("BallroomDomeGlass", bm_ellipsoid((0.0, 4.0, 8.2), (6.4, 10.8, 3.8), 36, 14, half_top=True), mat_glass))
    # Ornate gilded dome ribs + warm illuminated ballroom deck windows!
    for ri in range(6):
        ra = math.pi * ri / 6.0
        hull_objs.append(make_obj("DomeRib", bm_box((0.0, 4.0, 10.6), (6.5, 0.28, 1.6), rot=(0, 0, ra)), mat_gold))
    # Graceful curved golden pleasure-sail crest fin!
    hull_objs.append(make_obj("YachtSailFin", bm_airfoil_wing((0.0, -14.0, 6.2), 18.0, 1.6, (0.0, -28.0, 17.5), 7.5, 0.65, (1, 0, 0)), mat_gold, bevel_w=0.18))
    hull_objs.append(make_obj("ProwSpire", bm_cylinder_between((0.0, 37.0, 0.4), (0.0, 44.5, 1.6), 1.4, 0.28, 18), mat_gold))
    # Swept bronze pleasure-deck wings & warm lit casino promenade galleries!
    for sx in (-1.0, 1.0):
        hull_objs.append(make_obj("YachtWing", bm_airfoil_wing((sx * 12.2, -4.0, 0.2), 26.0, 2.2, (sx * 24.5, -18.0, -1.8), 11.5, 1.1, (sx * 0.14, 0, 0.99)), mat_bronze, bevel_w=0.22))
        hull_objs.append(make_obj("WingGoldEdge", bm_box((sx * 18.0, -10.0, 0.4), (5.5, 10.0, 0.35)), mat_gold, bevel_w=0.10))
        add_window_row(hull_objs, extra_objs, mat_dark, mat_win, (sx * 13.6, 14.0, 2.2), (sx * 13.4, -20.0, 2.2), 11, 0.45, 1.8, 0.85, (sx, 0, 0))
        add_turbolaser_barbette(hull_objs, mat_gold, mat_dark, (sx * 10.5, 16.0, 4.8), 0.72)
        add_ilm_engine_nacelle(hull_objs, extra_objs, mat_bronze, mat_gold, mat_dark, mat_eng, (sx * 6.4, -35.5, 0.4), 2.8, 6.5, petals=16)
    add_ilm_engine_nacelle(hull_objs, extra_objs, mat_bronze, mat_gold, mat_dark, mat_eng, (0.0, -35.5, 1.6), 3.2, 7.2, petals=16)

    add_capital_ilm_greebles(hull_objs, extra_objs, mat_gold, mat_dark, mat_bronze, deck_z=6.6, ventral_z=-6.2, y_front=22.0, y_back=-26.0, half_w=11.0, bridge_pos=(0.0, -18.0, 12.2), bridge_span=5.2, scale=0.46, seed=413)
    bake_and_export_glb("hutt_yacht", hull_objs, extra_objs, os.path.join(out_path, "hutt_yacht.glb"), res=res)


def build_hutt_cruiser(out_path, res=2048):
    """3951 BBY Hutt Cartel *Chelandion* / *Szajin*-class Heavy War Cruiser (`hutt_cruiser.glb`)."""
    reset_scene()
    hull_objs, extra_objs = [], []

    mat_bronze = make_ilm_bake_material("HC_Bronze", (0.50, 0.36, 0.18), (0.39, 0.28, 0.14), base_rough=0.36, base_metal=0.72, bevel_rad=0.28, ao_dist=14.0, panel_scale=0.055)
    mat_iron = make_ilm_bake_material("HC_Iron", (0.28, 0.27, 0.25), (0.21, 0.20, 0.19), base_rough=0.42, base_metal=0.68, bevel_rad=0.24, ao_dist=12.0, panel_scale=0.065)
    mat_gold = make_ilm_bake_material("HC_Gold", (0.72, 0.54, 0.18), (0.58, 0.42, 0.14), base_rough=0.24, base_metal=0.88, bevel_rad=0.18, ao_dist=9.0, panel_scale=0.08)
    mat_dark = make_ilm_bake_material("HC_Dark", (0.12, 0.11, 0.10), (0.08, 0.08, 0.07), base_rough=0.58, base_metal=0.56, bevel_rad=0.16, ao_dist=8.0, is_greeble=True)
    mat_win = make_emissive_material("Emissive_HCWin", (1.0, 0.68, 0.22), 3.0)
    mat_eng = make_emissive_material("Emissive_HCEng", (0.32, 1.0, 0.42), 3.8)

    # Heavy bulbous armored industrial Hutt warship (`+Y = +86` prow -> `-Y = -74` stern)
    rings = [
        ring_ellipse_at_y(0.0,  0.0,  86.0, 10.5,  8.5, 32, 2.6),
        ring_ellipse_at_y(0.0,  1.0,  56.0, 22.5, 15.5, 32, 2.6),
        ring_ellipse_at_y(0.0,  1.5,  10.0, 31.5, 19.5, 32, 2.6),
        ring_ellipse_at_y(0.0,  1.0, -38.0, 29.5, 18.0, 32, 2.6),
        ring_ellipse_at_y(0.0,  0.0, -72.0, 21.0, 13.5, 32, 2.4),
    ]
    hull_objs.append(make_obj("HuttCruiserHull", bm_loft_rings(rings, True, True), mat_iron, bevel_w=0.60))

    # Armored bronze dorsal shell carapace + gilded bridge dome + ornate prow battering crown!
    hull_objs.append(make_obj("BronzeCarapace", bm_ellipsoid((0.0, 4.0, 14.5), (22.0, 52.0, 9.5), 32, 14, half_top=True), mat_bronze))
    hull_objs.append(make_obj("HuttCitadel", bm_ellipsoid((0.0, -18.0, 24.5), (14.5, 22.0, 8.5), 28, 12, half_top=True), mat_gold))
    add_window_row(hull_objs, extra_objs, mat_dark, mat_win, (-10.0, 3.5, 26.0), (10.0, 3.5, 26.0), 9, 1.5, 0.5, 1.0, (0, 1, 0))
    # Tapered Ornate Gilded Hutt War-Prow Nosecone + Twin Forward Ion Rams!
    prow_h = [
        ring_ellipse_at_y(0.0, 0.0, 96.0,  4.8,  4.2, 24, 2.2),
        ring_ellipse_at_y(0.0, 0.0, 84.0, 11.4,  9.2, 28, 2.4),
    ]
    hull_objs.append(make_obj("ProwCrown", bm_loft_rings(prow_h, True, True), mat_gold, bevel_w=0.45))
    add_window_row(hull_objs, extra_objs, mat_dark, mat_win, (-6.2, 90.5, 3.6), (6.2, 90.5, 3.6), 6, 1.3, 0.8, 0.9, (0, 1, 0))
    for gy in (48.0, 24.0, 0.0, -24.0, -48.0):
        hull_objs.append(make_obj("BronzeRib", bm_box((0.0, gy, 18.5 if abs(gy) < 35 else 13.5), (26.0, 2.6, 3.2)), mat_gold, bevel_w=0.30))

    for sx in (-1.0, 1.0):
        hull_objs.append(make_obj("SideArmorPod", bm_ellipsoid((sx * 31.0, -4.0, 0.0), (8.5, 34.0, 9.5), 24, 12), mat_bronze))
        add_window_row(hull_objs, extra_objs, mat_dark, mat_win, (sx * 38.8, 22.0, 2.0), (sx * 38.8, -32.0, 2.0), 12, 0.5, 2.6, 0.9, (sx, 0, 0))
        for ty in (42.0, 8.0, -28.0):
            add_turbolaser_barbette(hull_objs, mat_gold, mat_dark, (sx * 22.5, ty, 19.5), 1.65)
        add_ilm_engine_nacelle(hull_objs, extra_objs, mat_bronze, mat_gold, mat_dark, mat_eng, (sx * 16.5, -75.0, 3.8), 5.8, 15.0, petals=18)
        add_ilm_engine_nacelle(hull_objs, extra_objs, mat_bronze, mat_gold, mat_dark, mat_eng, (sx * 9.5, -75.0, -5.2), 5.0, 14.0, petals=18)

    add_capital_ilm_greebles(hull_objs, extra_objs, mat_gold, mat_dark, mat_bronze, deck_z=19.2, ventral_z=-17.8, y_front=58.0, y_back=-56.0, half_w=24.0, bridge_pos=(0.0, -18.0, 32.8), bridge_span=11.0, scale=0.98, seed=414)
    bake_and_export_glb("hutt_cruiser", hull_objs, extra_objs, os.path.join(out_path, "hutt_cruiser.glb"), res=res)


# ================================================================================================
# EXCHANGE SYNDICATE FLEET (G0-T0 / NAR SHADDAA — 2 NEW HERO VESSELS!)
# ================================================================================================

def build_exchange_fighter(out_path, res=2048):
    """3951 BBY Exchange Syndicate Stealth-Gold Enforcer Starfighter (`exchange_fighter.glb`)."""
    reset_scene()
    hull_objs, extra_objs = [], []

    mat_obs = make_ilm_bake_material("Exch_Obsidian", (0.14, 0.15, 0.19), (0.10, 0.11, 0.14), base_rough=0.26, base_metal=0.78, bevel_rad=0.02, ao_dist=1.1, panel_scale=0.95)
    mat_gold = make_ilm_bake_material("Exch_Gold", (0.78, 0.58, 0.16), (0.64, 0.46, 0.12), base_rough=0.20, base_metal=0.92, bevel_rad=0.015, ao_dist=0.9, panel_scale=1.1)
    mat_ti = make_ilm_bake_material("Exch_Ti", (0.34, 0.36, 0.42), (0.24, 0.26, 0.31), base_rough=0.24, base_metal=0.86, bevel_rad=0.014, ao_dist=0.9, is_greeble=True)
    mat_dark = make_ilm_bake_material("Exch_Dark", (0.08, 0.09, 0.11), (0.05, 0.06, 0.08), base_rough=0.56, base_metal=0.54, bevel_rad=0.014, ao_dist=0.8, is_greeble=True)
    mat_glass = make_glass_material("CanopyGlass")
    mat_eng = make_emissive_material("Emissive_ExchEng", (1.0, 0.72, 0.18), 3.8)
    mat_gun = make_emissive_material("Emissive_ExchGun", (1.0, 0.76, 0.16), 3.4)
    mat_hud = make_emissive_material("Emissive_CockpitDim", (1.0, 0.68, 0.16), 1.9)

    # Razor-edged stealth diamond fuselage + swept quad-scissor crime-lord wings!
    core = [
        ring_xz_at_y(0.0, -0.04,  6.45, 0.24, 0.18, 0.14, 0.44, 0.58),
        ring_xz_at_y(0.0,  0.02,  3.25, 1.05, 0.54, 0.42, 0.50, 0.66),
        ring_xz_at_y(0.0,  0.06, -0.65, 1.54, 0.76, 0.56, 0.54, 0.70),
        ring_xz_at_y(0.0,  0.02, -4.45, 1.28, 0.62, 0.46, 0.60, 0.74),
    ]
    hull_objs.append(make_obj("ExchCore", bm_loft_rings(core, True, True), mat_obs, bevel_w=0.03))
    add_canopy_with_interior(hull_objs, extra_objs, mat_gold, mat_dark, mat_glass, mat_hud, (0.0, 0.85, 0.62), (0.68, 1.72, 0.42))
    hull_objs.append(make_obj("GoldNoseArrow", bm_box((0.0, 3.65, 0.48), (0.24, 1.75, 0.06)), mat_gold, bevel_w=0.015))

    for sx in (-1.0, 1.0):
        # Swept stealth twin-scissor obsidian wings inlaid with burnished gold chevron blades!
        hull_objs.append(make_obj("UpperBlade", bm_airfoil_wing((sx * 1.38, -0.85, 0.24), 4.25, 0.34, (sx * 5.85, -2.95, 1.45), 1.65, 0.14, (-sx * 0.24, 0, 0.97)), mat_obs, bevel_w=0.02))
        hull_objs.append(make_obj("LowerBlade", bm_airfoil_wing((sx * 1.38, -1.05, -0.22), 3.95, 0.30, (sx * 5.25, -2.75, -1.25), 1.55, 0.14, (sx * 0.24, 0, 0.97)), mat_obs, bevel_w=0.02))
        hull_objs.append(make_obj("GoldInlay", bm_box((sx * 3.35, -1.85, 0.84), (1.35, 0.85, 0.06), rot=(0, -sx * 0.24, 0)), mat_gold, bevel_w=0.012))
        add_laser_cannon(hull_objs, extra_objs, mat_gold, mat_dark, mat_gun, (sx * 5.85, -2.25, 1.45), 2.55, 0.088)
        add_laser_cannon(hull_objs, extra_objs, mat_gold, mat_dark, mat_gun, (sx * 5.25, -2.05, -1.25), 2.35, 0.085)
        add_ilm_engine_nacelle(hull_objs, extra_objs, mat_ti, mat_gold, mat_dark, mat_eng, (sx * 0.72, -4.65, 0.04), 0.56, 1.25, petals=14)

    add_fighter_ilm_detail(hull_objs, extra_objs, mat_ti, mat_dark, mat_gold, fuse_w=1.42, dorsal_z=0.74, ventral_z=-0.56, y_louver=-2.15, pylon_x=2.85, pylon_y=-1.45, pylon_z=-0.58, wingtip_x=5.88, wingtip_y=-2.95, wingtip_z=1.45, scale=0.98, seed=415)
    bake_and_export_glb("exchange_fighter", hull_objs, extra_objs, os.path.join(out_path, "exchange_fighter.glb"), res=res)


def build_exchange_yacht(out_path, res=2048):
    """3951 BBY *G0-T0's Vision*-class Exchange Stealth Command Luxury Yacht (`exchange_yacht.glb`)."""
    reset_scene()
    hull_objs, extra_objs = [], []

    mat_obs = make_ilm_bake_material("Vis_Obsidian", (0.14, 0.16, 0.21), (0.10, 0.11, 0.16), base_rough=0.24, base_metal=0.80, bevel_rad=0.20, ao_dist=10.0, panel_scale=0.08)
    mat_gold = make_ilm_bake_material("Vis_Gold", (0.78, 0.60, 0.18), (0.64, 0.48, 0.14), base_rough=0.20, base_metal=0.92, bevel_rad=0.14, ao_dist=8.0, panel_scale=0.10)
    mat_ti = make_ilm_bake_material("Vis_Ti", (0.34, 0.38, 0.45), (0.24, 0.27, 0.33), base_rough=0.24, base_metal=0.86, bevel_rad=0.14, ao_dist=7.0, is_greeble=True)
    mat_dark = make_ilm_bake_material("Vis_Dark", (0.09, 0.10, 0.13), (0.06, 0.07, 0.09), base_rough=0.56, base_metal=0.54, bevel_rad=0.12, ao_dist=6.0, is_greeble=True)
    mat_glass = make_glass_material("CanopyGlass")
    mat_visor = make_emissive_material("Emissive_VisionAmber", (1.0, 0.74, 0.20), 3.2)
    mat_eng = make_emissive_material("Emissive_VisionEng", (0.24, 0.88, 1.0), 3.8)

    # Iconic razor-sleek stealth crime-lord command yacht (`+Y = +64` prow -> `-Y = -56` stern)
    hull_r = [
        ring_xz_at_y(0.0, 0.0,  64.0,  3.8, 2.2, 1.8, 0.50, 0.60),
        ring_xz_at_y(0.0, 0.4,  38.0, 14.5, 5.8, 4.4, 0.58, 0.68),
        ring_xz_at_y(0.0, 0.8,   4.0, 23.5, 8.6, 6.4, 0.64, 0.72),
        ring_xz_at_y(0.0, 0.6, -30.0, 22.0, 8.2, 6.0, 0.68, 0.74),
        ring_xz_at_y(0.0, 0.2, -54.0, 14.5, 6.0, 4.6, 0.74, 0.78),
    ]
    hull_objs.append(make_obj("VisionHull", bm_loft_rings(hull_r, True, True), mat_obs, bevel_w=0.45))

    # Raised Stealth Command Penthouse + Wrap-Around Glowing Amber Crime-Lord Visor Deck!
    hull_objs.append(make_obj("CommandPenthouse", bm_box((0.0, -4.0, 10.6), (11.5, 26.0, 3.6)), mat_obs, bevel_w=0.38))
    hull_objs.append(make_obj("PenthouseGoldCap", bm_box((0.0, -6.0, 14.5), (9.2, 20.0, 0.9)), mat_gold, bevel_w=0.22))
    extra_objs.append(make_obj("PenthouseDomeGlass", bm_ellipsoid((0.0, 12.0, 11.4), (7.6, 11.5, 3.2), 32, 12, half_top=True), mat_glass))
    add_window_row(hull_objs, extra_objs, mat_dark, mat_visor, (-9.2, 22.4, 11.2), (9.2, 22.4, 11.2), 9, 1.5, 0.45, 0.85, (0, 1, 0))
    # Stealth dorsal sensor blade fin
    hull_objs.append(make_obj("StealthFin", bm_airfoil_wing((0.0, -24.0, 13.5), 22.0, 1.8, (0.0, -42.0, 25.0), 8.5, 0.65, (1, 0, 0)), mat_obs, bevel_w=0.20))
    hull_objs.append(make_obj("FinGoldEdge", bm_box((0.0, -28.0, 19.2), (0.95, 9.5, 0.45)), mat_gold))

    for sx in (-1.0, 1.0):
        # Swept razor stealth luxury wing-blades with burnished gold leading edges!
        hull_objs.append(make_obj("StealthWing", bm_airfoil_wing((sx * 21.0, -6.0, 0.4), 38.0, 3.2, (sx * 44.0, -28.0, -2.4), 14.5, 1.2, (sx * 0.10, 0, 0.99)), mat_obs, bevel_w=0.30))
        hull_objs.append(make_obj("WingGoldTrim", bm_box((sx * 31.0, -14.0, 0.4), (9.5, 12.0, 0.42)), mat_gold, bevel_w=0.14))
        add_window_row(hull_objs, extra_objs, mat_dark, mat_visor, (sx * 23.0, 18.0, 3.2), (sx * 22.2, -32.0, 3.2), 12, 0.5, 2.5, 0.8, (sx, 0, 0))
        add_turbolaser_barbette(hull_objs, mat_gold, mat_dark, (sx * 14.5, 22.0, 8.2), 1.15)
        add_turbolaser_barbette(hull_objs, mat_gold, mat_dark, (sx * 16.0, -26.0, 8.8), 1.10)
        # Quad cyan-gold stealth ion drives!
        add_ilm_engine_nacelle(hull_objs, extra_objs, mat_ti, mat_gold, mat_dark, mat_eng, (sx * 9.8, -56.0, 1.8), 3.8, 9.5, petals=16)
        add_ilm_engine_nacelle(hull_objs, extra_objs, mat_ti, mat_gold, mat_dark, mat_eng, (sx * 5.2, -56.0, -2.4), 3.1, 8.5, petals=16)

    add_capital_ilm_greebles(hull_objs, extra_objs, mat_ti, mat_dark, mat_gold, deck_z=8.4, ventral_z=-6.2, y_front=34.0, y_back=-40.0, half_w=18.0, bridge_pos=(0.0, -6.0, 15.4), bridge_span=8.0, scale=0.64, seed=416)
    bake_and_export_glb("exchange_yacht", hull_objs, extra_objs, os.path.join(out_path, "exchange_yacht.glb"), res=res)


BUILDERS = {
    "sith_interceptor": build_sith_interceptor,
    "herald_gunship": build_herald_gunship,
    "interdictor_cruiser": build_interdictor_cruiser,
    "centurion_dreadnought": build_centurion_dreadnought,
    "foray_cruiser": build_foray_cruiser,
    "inexpugnable_carrier": build_inexpugnable_carrier,
    "republic_battleship": build_republic_battleship,
    "mando_davaab": build_mando_davaab,
    "mando_basilisk": build_mando_basilisk,
    "mando_jehaveyir": build_mando_jehaveyir,
    "mando_kandosii": build_mando_kandosii,
    "hutt_fighter": build_hutt_fighter,
    "hutt_yacht": build_hutt_yacht,
    "hutt_cruiser": build_hutt_cruiser,
    "exchange_fighter": build_exchange_fighter,
    "exchange_yacht": build_exchange_yacht,
}


def main():
    argv = sys.argv[sys.argv.index("--") + 1:] if "--" in sys.argv else []
    ap = argparse.ArgumentParser()
    ap.add_argument("--out", required=True)
    ap.add_argument("--ships", default=",".join(BUILDERS.keys()))
    ap.add_argument("--res", type=int, default=2048)
    args = ap.parse_args(argv)

    os.makedirs(args.out, exist_ok=True)
    for name in [s.strip() for s in args.ships.split(",") if s.strip()]:
        if name not in BUILDERS:
            print(f"[WARN] Unknown ship '{name}'")
            continue
        print(f"=== Building & Cycles-Baking {name} ({args.res}x{args.res} PBR on RX 7900 XTX HIP) ===")
        BUILDERS[name](args.out, res=args.res)


if __name__ == "__main__":
    main()
