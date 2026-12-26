"""
Project Redemption — Headless Blender 4.5 + AMD RX 7900 XTX HIP GPU Cycles-Baked
3951 BBY Civilian, Commerce, Czerka & Orbital Queue Fleet (`build_civilian_traffic.py`)

Builds and 2048x2048 Cycles-bakes all 7 canon 3951 BBY galactic commerce / Onderon orbital queue ships:
  1. `dynamic_merchant`  — *Dynamic*-class Civilian/Exchange Smuggler Freighter
  2. `lethisk_freighter` — *Lethisk*-class Asymmetric Armed Smuggler Freighter
  3. `class_vi_hauler`   — Czerka *Class VI* Modular Bulk Cargo Hauler
  4. `ministry_shuttle`  — Onderon *Ministry*-class Diplomatic / Orbital Tri-Wing Shuttle
  5. `holonet_comms`     — *HoloNet* Long-Range Comms Relay Ship (dual parabolic dishes!)
  6. `kt400_carrier`     — *KT-400* Tri-Hull Military Droid & Cargo Carrier
  7. `tibanna_tanker`    — *Tibanna-IX* Pressurized Cryo-Fuel Tanker Barge (4 cryo spheres!)
"""

import argparse
import math
import os
import sys

SCRIPT_DIR = os.path.dirname(os.path.abspath(__file__))
if SCRIPT_DIR not in sys.path:
    sys.path.insert(0, SCRIPT_DIR)

from build_hero_ships import (
    add_canopy_with_interior,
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
from build_faction_fleets import add_window_row


def build_dynamic_merchant(out_path, res=2048):
    """Weathered slate-blue & cream *Dynamic*-class Civilian Merchant Freighter (`dynamic_merchant.glb`)."""
    reset_scene()
    hull_objs, extra_objs = [], []

    mat_hull = make_ilm_bake_material("DynM_Cream", (0.64, 0.65, 0.62), (0.54, 0.56, 0.53), base_rough=0.44, base_metal=0.26, bevel_rad=0.05, ao_dist=2.4, panel_scale=0.42)
    mat_blue = make_ilm_bake_material("DynM_SlateBlue", (0.20, 0.34, 0.48), (0.15, 0.26, 0.38), base_rough=0.42, base_metal=0.22, bevel_rad=0.04, ao_dist=2.0, panel_scale=0.50)
    mat_ti = make_ilm_bake_material("DynM_Ti", (0.36, 0.39, 0.44), (0.26, 0.29, 0.34), base_rough=0.28, base_metal=0.82, bevel_rad=0.025, ao_dist=1.6, is_greeble=True)
    mat_dark = make_ilm_bake_material("DynM_Dark", (0.12, 0.13, 0.16), (0.08, 0.09, 0.11), base_rough=0.58, base_metal=0.52, bevel_rad=0.02, ao_dist=1.4, is_greeble=True)
    mat_glass = make_glass_material("CanopyGlass")
    mat_win = make_emissive_material("Emissive_DynWin", (1.0, 0.68, 0.24), 2.8)
    mat_eng = make_emissive_material("Emissive_DynEng", (1.0, 0.46, 0.14), 3.6)

    stations = [
        (5.2, 4.2, 1.0, 0.8),
        (2.4, 7.6, 1.45, 1.15),
        (-0.8, 8.6, 1.65, 1.28),
        (-4.8, 7.2, 1.48, 1.16),
        (-8.6, 4.8, 1.12, 0.88),
    ]
    rings = [ring_xz_at_y(0.0, 0.0, y, hw, th, bh, 0.68, 0.70) for (y, hw, th, bh) in stations]
    hull_objs.append(make_obj("MerchantSaucer", bm_loft_rings(rings, True, True), mat_hull, bevel_w=0.08))
    hull_objs.append(make_obj("CoreDeck", bm_cylinder_between((0.0, -0.4, 1.45), (0.0, -0.4, 2.05), 4.0, 3.2, 32), mat_hull, bevel_w=0.06))
    hull_objs.append(make_obj("BridgeNeck", bm_box((0.0, 6.2, 0.45), (1.65, 3.8, 0.88)), mat_hull, bevel_w=0.07))
    add_canopy_with_interior(hull_objs, extra_objs, mat_ti, mat_dark, mat_glass, mat_win, (0.0, 8.2, 0.95), (1.18, 1.68, 0.56))
    for sx in (-1.0, 1.0):
        hull_objs.append(make_obj("Mandible", bm_box((sx * 3.4, 6.2, -0.05), (1.45, 3.9, 0.68)), mat_hull, bevel_w=0.07))
        hull_objs.append(make_obj("BlueStripe", bm_box((sx * 3.4, 6.5, 0.66), (1.15, 2.8, 0.08)), mat_blue, bevel_w=0.02))
        hull_objs.append(make_obj("CargoPod", bm_box((sx * 5.8, -1.6, 1.65), (1.45, 2.9, 0.45)), mat_blue, bevel_w=0.04))
        hull_objs.append(make_obj("DockRing", bm_cylinder_between((sx * 8.1, -0.8, 0.0), (sx * 9.2, -0.8, 0.0), 1.18, 1.05, 24), mat_ti))
        hull_objs.append(make_obj("DockInner", bm_cylinder_between((sx * 9.0, -0.8, 0.0), (sx * 9.3, -0.8, 0.0), 0.78, 0.72, 20), mat_dark))
        # Pass 14 Corellian Merchant Kitbash: dorsal radiator pits, exhaust vents, pipes & waist ribs!
        hull_objs.append(make_obj("MerchPit", bm_box((sx * 2.8, -4.6, 1.48), (1.35, 2.25, 0.14)), mat_dark, bevel_w=0.03))
        for ri in range(6):
            hull_objs.append(make_obj("MerchSlat", bm_box((sx * 2.8, -2.8 - ri * 0.72, 1.56), (1.15, 0.11, 0.06)), mat_ti))
        populate_trench_greebles(hull_objs, mat_ti, mat_dark, (sx * 2.8, -4.6, 1.54), (1.2, 2.0, 0.18), density=18, seed=310 + int(sx * 7))
        for vx, vy in ((4.2, -3.2), (4.8, -4.6), (3.9, -6.0)):
            hull_objs.append(make_obj("MerchVent", bm_cylinder_between((sx * vx, vy, 1.32), (sx * vx, vy, 1.52), 0.52, 0.48, 18), mat_ti))
            hull_objs.append(make_obj("MerchVentHole", bm_cylinder_between((sx * vx, vy, 1.42), (sx * vx, vy, 1.54), 0.36, 0.36, 16), mat_dark))
        for ry, rx_m in ((1.8, 7.6), (-0.8, 8.6), (-3.4, 7.8), (-6.2, 6.2)):
            hull_objs.append(make_obj("MerchWaistRib", bm_box((sx * rx_m, ry, 0.0), (0.24, 0.22, 0.46)), mat_ti, bevel_w=0.03))
        extra_objs.append(make_obj("MerchHeadlight", bm_box((sx * 3.4, 10.15, -0.05), (0.22, 0.08, 0.14)), mat_win))
        add_ilm_engine_nacelle(hull_objs, extra_objs, mat_ti, mat_ti, mat_dark, mat_eng, (sx * 2.55, -8.8, 0.25), 1.38, 2.1, petals=16)
    for ri in range(8):
        ra = ri * math.pi * 0.25
        hull_objs.append(make_obj("MerchCoreRib", bm_box((math.cos(ra) * 2.7, -0.4 + math.sin(ra) * 2.7, 2.04), (0.20, 0.72, 0.06), rot=(0, 0, ra + math.pi * 0.5)), mat_ti))
    add_parabolic_dish(hull_objs, extra_objs, mat_ti, mat_dark, mat_win, (4.6, 4.4, 1.18), (0.20, 0.85, 0.48), 0.82, 0.25)

    bake_and_export_glb("dynamic_merchant", hull_objs, extra_objs, os.path.join(out_path, "dynamic_merchant.glb"), res=res)


def build_lethisk_freighter(out_path, res=2048):
    """Asymmetric twin-boom Exchange *Lethisk*-class Armed Freighter (`lethisk_freighter.glb`)."""
    reset_scene()
    hull_objs, extra_objs = [], []

    mat_arm = make_ilm_bake_material("Leth_Rust", (0.46, 0.36, 0.30), (0.36, 0.28, 0.23), base_rough=0.46, base_metal=0.38, bevel_rad=0.08, ao_dist=3.6, panel_scale=0.25)
    mat_gold = make_ilm_bake_material("Leth_Ochre", (0.64, 0.44, 0.14), (0.50, 0.34, 0.10), base_rough=0.38, base_metal=0.32, bevel_rad=0.06, ao_dist=2.8, panel_scale=0.32)
    mat_ti = make_ilm_bake_material("Leth_Ti", (0.36, 0.39, 0.44), (0.26, 0.29, 0.34), base_rough=0.28, base_metal=0.82, bevel_rad=0.04, ao_dist=2.2, is_greeble=True)
    mat_dark = make_ilm_bake_material("Leth_Dark", (0.12, 0.13, 0.16), (0.08, 0.09, 0.11), base_rough=0.58, base_metal=0.54, bevel_rad=0.04, ao_dist=2.0, is_greeble=True)
    mat_glass = make_glass_material("CanopyGlass")
    mat_win = make_emissive_material("Emissive_LethWin", (1.0, 0.62, 0.20), 2.8)
    mat_eng = make_emissive_material("Emissive_LethEng", (1.0, 0.44, 0.12), 3.6)

    # Heavy asymmetric armored cargo hull + offset starboard cockpit boom & port twin laser pod!
    main = [
        ring_xz_at_y(-1.5, 0.0,  16.5, 4.4, 2.8, 2.4, 0.68, 0.72),
        ring_xz_at_y(-1.2, 0.2,   4.0, 7.6, 4.2, 3.6, 0.72, 0.76),
        ring_xz_at_y(-0.8, 0.2, -10.5, 8.2, 4.4, 3.8, 0.74, 0.78),
        ring_xz_at_y(-0.4, 0.0, -17.5, 6.2, 3.4, 3.0, 0.78, 0.80),
    ]
    hull_objs.append(make_obj("LethMain", bm_loft_rings(main, True, True), mat_arm, bevel_w=0.18))
    # Starboard cantilevered command bridge arm!
    hull_objs.append(make_obj("StbdArm", bm_box((7.2, 2.5, 0.8), (4.6, 3.4, 1.4)), mat_ti, bevel_w=0.14))
    hull_objs.append(make_obj("StbdCockpit", bm_box((11.4, 7.5, 1.2), (2.4, 7.2, 1.85)), mat_arm, bevel_w=0.16))
    add_canopy_with_interior(hull_objs, extra_objs, mat_ti, mat_dark, mat_glass, mat_win, (11.4, 12.6, 2.4), (1.75, 2.4, 0.88))
    hull_objs.append(make_obj("DorsalGunTower", bm_ellipsoid((-1.5, -2.0, 4.5), (2.6, 2.8, 1.4), 20, 8, half_top=True), mat_ti))
    add_laser_cannon(hull_objs, extra_objs, mat_ti, mat_dark, mat_win, (-2.2, 0.2, 5.2), 4.6, 0.22)
    add_laser_cannon(hull_objs, extra_objs, mat_ti, mat_dark, mat_win, (-0.8, 0.2, 5.2), 4.6, 0.22)
    # Cargo clamps, ochre Exchange markings & Pass 14 Heavy Armored Smuggler Frigate Kitbash ("Iron Ledger"!)
    hull_objs.append(make_obj("ExchangeBand", bm_box((-1.2, 3.0, 4.3), (5.8, 4.2, 0.25)), mat_gold, bevel_w=0.05))
    hull_objs.append(make_obj("PortPod", bm_box((-10.4, -2.5, -0.4), (2.6, 8.8, 2.2)), mat_gold, bevel_w=0.14))
    # Heavy transverse dorsal bulkhead ribs + braided twin dorsal fuel pipes + mechanical pit!
    for ry in (11.5, 5.5, -0.5, -6.5, -12.5):
        hull_objs.append(make_obj("LethRib", bm_box((-1.0, ry, 4.45), (5.4 if abs(ry) < 9 else 3.8, 0.55, 0.48)), mat_ti, bevel_w=0.08))
    for px in (-4.4, 2.2):
        hull_objs.append(make_obj("LethFuelPipe", bm_cylinder_between((px, 10.5, 4.6), (px, -16.2, 3.8), 0.36, 0.36, 12), mat_ti))
    hull_objs.append(make_obj("LethMechPit", bm_box((-1.2, -9.8, 4.45), (3.8, 4.6, 0.35)), mat_dark, bevel_w=0.08))
    populate_trench_greebles(hull_objs, mat_ti, mat_dark, (-1.2, -9.8, 4.68), (3.5, 4.2, 0.45), density=26, seed=322)
    # Recessed side cargo bay hatches + cantilevered bridge structural truss struts + comms dish + armored weapon sponsons!
    hull_objs.append(make_obj("LethCargoDoorL", bm_box((-13.1, -2.5, -0.4), (0.35, 5.2, 1.5)), mat_dark, bevel_w=0.06))
    for di in range(5):
        hull_objs.append(make_obj("LethDoorRib", bm_box((-13.3, 1.8 - di * 2.1, -0.4), (0.20, 0.22, 1.6)), mat_ti))
    hull_objs.append(make_obj("StbdStrutF", bm_cylinder_between((6.2, 6.4, 0.6), (9.8, 9.8, 1.0), 0.38, 0.32, 10), mat_dark))
    hull_objs.append(make_obj("StbdStrutB", bm_cylinder_between((6.4, -1.6, 0.6), (9.8, -3.4, 0.8), 0.38, 0.32, 10), mat_dark))
    hull_objs.append(make_obj("LethMast", bm_cylinder_between((11.4, 4.0, 3.1), (11.4, 3.6, 6.8), 0.22, 0.08, 10), mat_ti))
    add_parabolic_dish(hull_objs, extra_objs, mat_ti, mat_dark, mat_win, (-6.8, 6.8, 4.4), (-0.15, 0.85, 0.50), 1.65, 0.55)
    # Twin Exchange missile/turret hardpoint sponsons on prow & ventral flanks
    for sx in (-1.0, 1.0):
        hull_objs.append(make_obj("LethHardSponson", bm_box((-1.2 + sx * 6.8, 8.2, 1.8), (1.25, 2.8, 1.05)), mat_dark, bevel_w=0.10))
        extra_objs.append(make_obj("LethHeadlamp", bm_box((-1.5 + sx * 2.8, 16.6, 0.2), (0.45, 0.14, 0.30)), mat_win))
    hull_objs.append(make_obj("LethVentralKeel", bm_box((-1.0, -3.0, -4.1), (3.4, 11.5, 0.95)), mat_dark, bevel_w=0.14))
    for ex, ey in ((-5.2, -0.6), (1.2, 0.8), (11.0, 0.8)):
        add_ilm_engine_nacelle(hull_objs, extra_objs, mat_ti, mat_ti, mat_dark, mat_eng, (ex, -18.5 if ex < 6 else -1.5, ey), 2.1, 4.5, petals=14)

    bake_and_export_glb("lethisk_freighter", hull_objs, extra_objs, os.path.join(out_path, "lethisk_freighter.glb"), res=res)


def build_class_vi_hauler(out_path, res=2048):
    """Czerka *Class VI* Modular Bulk Cargo Freighter (`class_vi_hauler.glb`)."""
    reset_scene()
    hull_objs, extra_objs = [], []

    mat_spine = make_ilm_bake_material("CVI_Steel", (0.36, 0.39, 0.44), (0.28, 0.30, 0.35), base_rough=0.40, base_metal=0.68, bevel_rad=0.14, ao_dist=6.0, panel_scale=0.14)
    mat_c1 = make_ilm_bake_material("CVI_RustCrate", (0.58, 0.28, 0.14), (0.46, 0.22, 0.10), base_rough=0.48, base_metal=0.28, bevel_rad=0.10, ao_dist=4.5, panel_scale=0.22)
    mat_c2 = make_ilm_bake_material("CVI_OchreCrate", (0.64, 0.48, 0.16), (0.52, 0.38, 0.12), base_rough=0.46, base_metal=0.28, bevel_rad=0.10, ao_dist=4.5, panel_scale=0.22)
    mat_c3 = make_ilm_bake_material("CVI_TealCrate", (0.20, 0.40, 0.42), (0.15, 0.32, 0.34), base_rough=0.46, base_metal=0.28, bevel_rad=0.10, ao_dist=4.5, panel_scale=0.22)
    mat_dark = make_ilm_bake_material("CVI_Dark", (0.12, 0.13, 0.16), (0.08, 0.09, 0.11), base_rough=0.58, base_metal=0.54, bevel_rad=0.08, ao_dist=4.0, is_greeble=True)
    mat_win = make_emissive_material("Emissive_CVIWin", (1.0, 0.72, 0.26), 2.8)
    mat_eng = make_emissive_material("Emissive_CVIEng", (1.0, 0.46, 0.14), 3.6)

    # Central heavy industrial girder spine (`+Y = +32` bow bridge -> `-Y = -30` engine block!)
    hull_objs.append(make_obj("CentralSpine", bm_box((0.0, 0.0, 0.0), (4.2, 26.0, 3.6)), mat_spine, bevel_w=0.22))
    # Tapered Forward Armored Tug Command Cab with Proud Mullioned Viewport Gallery + Sensor Aerials!
    cab_r = [
        ring_xz_at_y(0.0, 1.6, 35.5, 4.4, 2.8, 2.4, 0.64, 0.72),
        ring_xz_at_y(0.0, 1.8, 29.5, 7.0, 4.4, 3.8, 0.72, 0.76),
        ring_xz_at_y(0.0, 1.6, 24.0, 6.6, 4.2, 3.6, 0.74, 0.78),
    ]
    hull_objs.append(make_obj("TugCab", bm_loft_rings(cab_r, True, True), mat_spine, bevel_w=0.26))
    hull_objs.append(make_obj("CabMast", bm_cylinder_between((0.0, 29.0, 6.2), (0.0, 28.5, 11.5), 0.36, 0.14, 10), mat_dark))
    add_window_row(hull_objs, extra_objs, mat_dark, mat_win, (-3.6, 35.8, 2.8), (3.6, 35.8, 2.8), 6, 0.9, 0.6, 0.85, (0, 1, 0))
    # 12 Strapped Modular Intermodal Star Wars Cargo Containers with Corrugated Strakes & Spine Piping!
    crates = [mat_c1, mat_c2, mat_c3]
    for ci, cy in enumerate((15.0, 3.5, -8.0, -19.5)):
        for sx in (-1.0, 1.0):
            for sz in (-1.0, 1.0):
                cm = crates[(ci + (0 if sx > 0 else 1) + (0 if sz > 0 else 2)) % 3]
                hull_objs.append(make_obj("CargoBox", bm_box((sx * 7.8, cy, sz * 3.4), (3.4, 4.8, 2.7)), cm, bevel_w=0.14))
                hull_objs.append(make_obj("ClampBand", bm_box((sx * 7.8, cy, sz * 3.4), (3.6, 0.65, 2.9)), mat_dark))
                # Pass 14 corrugated container armor rib-strakes + corner bumper brackets
                for rj in (-2.6, 2.6):
                    hull_objs.append(make_obj("CrateRib", bm_box((sx * 7.8, cy + rj, sz * 3.4), (3.52, 0.28, 2.82)), mat_spine))
    for sx in (-1.0, 1.0):
        hull_objs.append(make_obj("SpinePipeTop", bm_cylinder_between((sx * 2.6, -24.0, 4.1), (sx * 2.6, 24.0, 4.1), 0.45, 0.45, 12), mat_spine))
        hull_objs.append(make_obj("SpinePipeBot", bm_cylinder_between((sx * 2.6, -24.0, -4.1), (sx * 2.6, 24.0, -4.1), 0.45, 0.45, 12), mat_spine))
        extra_objs.append(make_obj("CabFlood", bm_box((sx * 3.2, 35.7, 0.4), (0.55, 0.20, 0.35)), mat_win))
    populate_trench_greebles(hull_objs, mat_spine, mat_dark, (0.0, 0.0, 3.9), (3.4, 21.0, 0.7), density=30, seed=333)
    hull_objs.append(make_obj("CabSensorBar", bm_box((0.0, 28.5, 9.6), (2.8, 0.32, 0.32)), mat_spine))
    # Heavy aft industrial pusher engineering block + 4 circular drive pods
    hull_objs.append(make_obj("EngBlock", bm_box((0.0, -28.0, 0.0), (10.5, 4.5, 5.8)), mat_spine, bevel_w=0.26))
    for ex, ez in ((-6.2, 2.6), (6.2, 2.6), (-6.2, -2.6), (6.2, -2.6)):
        add_ilm_engine_nacelle(hull_objs, extra_objs, mat_spine, mat_spine, mat_dark, mat_eng, (ex, -33.5, ez), 2.5, 5.5, petals=14)

    bake_and_export_glb("class_vi_hauler", hull_objs, extra_objs, os.path.join(out_path, "class_vi_hauler.glb"), res=res)


def build_ministry_shuttle(out_path, res=2048):
    """Onderon *Ministry*-class Diplomatic & Orbital Tri-Wing Shuttle (`ministry_shuttle.glb`)."""
    reset_scene()
    hull_objs, extra_objs = [], []

    mat_ivory = make_ilm_bake_material("Min_Ivory", (0.80, 0.78, 0.72), (0.70, 0.68, 0.63), base_rough=0.30, base_metal=0.24, bevel_rad=0.06, ao_dist=2.4, panel_scale=0.38)
    mat_gold = make_ilm_bake_material("Min_RoyalGold", (0.74, 0.56, 0.16), (0.60, 0.44, 0.12), base_rough=0.22, base_metal=0.88, bevel_rad=0.04, ao_dist=2.0, panel_scale=0.45)
    mat_ti = make_ilm_bake_material("Min_Ti", (0.38, 0.41, 0.47), (0.28, 0.31, 0.36), base_rough=0.24, base_metal=0.86, bevel_rad=0.03, ao_dist=1.6, is_greeble=True)
    mat_dark = make_ilm_bake_material("Min_Dark", (0.12, 0.13, 0.16), (0.08, 0.09, 0.11), base_rough=0.56, base_metal=0.54, bevel_rad=0.03, ao_dist=1.4, is_greeble=True)
    mat_glass = make_glass_material("CanopyGlass")
    mat_win = make_emissive_material("Emissive_MinWin", (1.0, 0.74, 0.28), 2.8)
    mat_eng = make_emissive_material("Emissive_MinEng", (0.28, 0.86, 1.0), 3.6)

    body = [
        ring_xz_at_y(0.0, -0.2,  10.8, 1.1, 0.8, 0.7, 0.60, 0.76),
        ring_xz_at_y(0.0,  0.1,   5.4, 2.4, 1.8, 1.4, 0.64, 0.80),
        ring_xz_at_y(0.0,  0.2,  -1.8, 3.1, 2.4, 1.7, 0.68, 0.82),
        ring_xz_at_y(0.0,  0.0,  -8.4, 2.6, 2.0, 1.5, 0.74, 0.84),
    ]
    hull_objs.append(make_obj("ShuttleHull", bm_loft_rings(body, True, True), mat_ivory, bevel_w=0.08))
    add_canopy_with_interior(hull_objs, extra_objs, mat_gold, mat_dark, mat_glass, mat_win, (0.0, 6.4, 1.55), (1.45, 2.35, 0.76))
    # Tall regal dorsal fin + twin wide swept diplomatic wings!
    hull_objs.append(make_obj("RegalFin", bm_airfoil_wing((0.0, -2.0, 2.3), 8.8, 0.45, (0.0, -5.8, 9.8), 2.8, 0.18, (1, 0, 0)), mat_ivory, bevel_w=0.04))
    hull_objs.append(make_obj("FinGold", bm_box((0.0, -3.8, 6.2), (0.34, 2.6, 1.2)), mat_gold, bevel_w=0.02))
    for sx in (-1.0, 1.0):
        hull_objs.append(make_obj("DipWing", bm_airfoil_wing((sx * 2.9, -1.5, -0.3), 7.4, 0.55, (sx * 10.6, -4.6, -2.6), 2.6, 0.22, (sx * 0.24, 0, 0.97)), mat_ivory, bevel_w=0.04))
        hull_objs.append(make_obj("WingGold", bm_box((sx * 6.5, -2.9, -1.2), (1.8, 2.2, 0.10), rot=(0, sx * 0.24, 0)), mat_gold, bevel_w=0.02))
        add_window_row(hull_objs, extra_objs, mat_dark, mat_win, (sx * 3.15, 2.5, 0.9), (sx * 2.95, -5.5, 0.9), 5, 0.2, 0.9, 0.45, (sx, 0, 0))
        # Pass 14 Diplomatic Shuttle Detail: gilded intake cowls, wing-root strakes, ventral landing pods & nav beacons
        hull_objs.append(make_obj("ShuttleIntake", bm_box((sx * 3.25, 2.2, -0.55), (0.62, 2.4, 0.52)), mat_ti, bevel_w=0.06))
        hull_objs.append(make_obj("ShuttleIntakeHole", bm_box((sx * 3.25, 4.65, -0.55), (0.46, 0.16, 0.36)), mat_dark))
        hull_objs.append(make_obj("ShuttleGoldTrim", bm_box((sx * 3.10, -1.6, 1.62), (0.14, 5.2, 0.12)), mat_gold))
        hull_objs.append(make_obj("ShuttleSkid", bm_box((sx * 1.85, -1.2, -1.85), (0.48, 3.6, 0.32)), mat_dark, bevel_w=0.05))
        add_ilm_engine_nacelle(hull_objs, extra_objs, mat_ti, mat_gold, mat_dark, mat_eng, (sx * 1.65, -8.8, 0.2), 1.05, 2.1, petals=14)
    hull_objs.append(make_obj("ShuttleCrest", bm_cylinder_between((0.0, 2.6, 2.35), (0.0, 2.2, 4.2), 0.12, 0.04, 10), mat_gold))

    bake_and_export_glb("ministry_shuttle", hull_objs, extra_objs, os.path.join(out_path, "ministry_shuttle.glb"), res=res)


def build_holonet_comms(out_path, res=2048):
    """*HoloNet* Long-Range Subspace Comms Relay Ship (`holonet_comms.glb`)."""
    reset_scene()
    hull_objs, extra_objs = [], []

    mat_white = make_ilm_bake_material("HN_White", (0.76, 0.78, 0.82), (0.66, 0.68, 0.72), base_rough=0.34, base_metal=0.36, bevel_rad=0.10, ao_dist=4.5, panel_scale=0.18)
    mat_teal = make_ilm_bake_material("HN_Teal", (0.16, 0.44, 0.54), (0.12, 0.34, 0.44), base_rough=0.36, base_metal=0.34, bevel_rad=0.08, ao_dist=3.6, panel_scale=0.22)
    mat_ti = make_ilm_bake_material("HN_Ti", (0.40, 0.44, 0.50), (0.30, 0.33, 0.38), base_rough=0.24, base_metal=0.86, bevel_rad=0.06, ao_dist=3.0, is_greeble=True)
    mat_dark = make_ilm_bake_material("HN_Dark", (0.12, 0.14, 0.18), (0.08, 0.10, 0.13), base_rough=0.56, base_metal=0.54, bevel_rad=0.06, ao_dist=2.8, is_greeble=True)
    mat_cyan = make_emissive_material("Emissive_HoloCyan", (0.20, 0.88, 1.0), 3.4)
    mat_win = make_emissive_material("Emissive_HNWin", (1.0, 0.74, 0.28), 2.6)
    mat_eng = make_emissive_material("Emissive_HNEng", (0.24, 0.84, 1.0), 3.6)

    # Central cylindrical transceiver core + open truss boom + giant dorsal & ventral parabolic dishes!
    hull_objs.append(make_obj("CoreBus", bm_cylinder_between((0.0, -18.0, 0.0), (0.0, 14.0, 0.0), 3.8, 3.4, 28), mat_white, bevel_w=0.12))
    hull_objs.append(make_obj("SensorNode", bm_box((0.0, 17.0, 0.0), (4.6, 4.2, 3.6)), mat_teal, bevel_w=0.18))
    add_window_row(hull_objs, extra_objs, mat_dark, mat_win, (-3.4, 21.4, 1.2), (3.4, 21.4, 1.2), 5, 0.9, 0.35, 0.65, (0, 1, 0))
    # Dual colossal subspace parabolic dishes (dorsal & starboard!) + glowing HoloNet telemetry beacons!
    add_parabolic_dish(hull_objs, extra_objs, mat_white, mat_dark, mat_cyan, (0.0, 4.0, 5.2), (0.0, 0.35, 0.94), 6.2, 2.2)
    add_parabolic_dish(hull_objs, extra_objs, mat_white, mat_dark, mat_cyan, (0.0, -5.0, -5.2), (0.0, 0.20, -0.98), 4.8, 1.7)
    for sx in (-1.0, 1.0):
        # Wide skeletal solar/radiator transceiver array wings with Pass 14 heat-sink ribs & truss collars!
        hull_objs.append(make_obj("ArrayMast", bm_cylinder_between((sx * 3.5, -2.0, 0.0), (sx * 16.5, -2.0, 0.0), 0.75, 0.55, 12), mat_ti))
        hull_objs.append(make_obj("RadiatorPanel", bm_box((sx * 11.2, -2.0, 0.0), (5.2, 4.6, 0.28)), mat_teal, bevel_w=0.05))
        for ri in range(5):
            hull_objs.append(make_obj("RadFrame", bm_box((sx * (6.8 + ri * 2.2), -2.0, 0.0), (0.22, 4.85, 0.42)), mat_ti))
        extra_objs.append(make_obj("RelayStrip", bm_box((sx * 16.8, -2.0, 0.0), (0.45, 3.8, 0.45)), mat_cyan))
        add_ilm_engine_nacelle(hull_objs, extra_objs, mat_ti, mat_ti, mat_dark, mat_eng, (sx * 3.2, -19.5, 0.0), 2.1, 4.6, petals=14)
    for cy in (-14.0, -7.0, 0.0, 7.0, 12.0):
        hull_objs.append(make_obj("BusRing", bm_cylinder_between((0.0, cy - 0.55, 0.0), (0.0, cy + 0.55, 0.0), 4.05, 4.05, 24), mat_ti, bevel_w=0.06))
    populate_trench_greebles(hull_objs, mat_ti, mat_dark, (0.0, 17.0, 3.8), (3.8, 3.4, 0.55), density=20, seed=344)

    bake_and_export_glb("holonet_comms", hull_objs, extra_objs, os.path.join(out_path, "holonet_comms.glb"), res=res)


def build_kt400_carrier(out_path, res=2048):
    """*KT-400* Tri-Hull Military Droid & Cargo Carrier (`kt400_carrier.glb`)."""
    reset_scene()
    hull_objs, extra_objs = [], []

    mat_olive = make_ilm_bake_material("KT_Olive", (0.44, 0.47, 0.40), (0.35, 0.38, 0.32), base_rough=0.44, base_metal=0.38, bevel_rad=0.14, ao_dist=5.5, panel_scale=0.18)
    mat_ochre = make_ilm_bake_material("KT_Ochre", (0.64, 0.44, 0.14), (0.50, 0.34, 0.10), base_rough=0.42, base_metal=0.28, bevel_rad=0.10, ao_dist=4.5, panel_scale=0.22)
    mat_ti = make_ilm_bake_material("KT_Ti", (0.36, 0.39, 0.44), (0.26, 0.29, 0.34), base_rough=0.28, base_metal=0.82, bevel_rad=0.08, ao_dist=3.6, is_greeble=True)
    mat_dark = make_ilm_bake_material("KT_Dark", (0.12, 0.13, 0.16), (0.08, 0.09, 0.11), base_rough=0.58, base_metal=0.54, bevel_rad=0.08, ao_dist=3.4, is_greeble=True)
    mat_win = make_emissive_material("Emissive_KTWin", (1.0, 0.68, 0.24), 2.8)
    mat_eng = make_emissive_material("Emissive_KTEng", (1.0, 0.44, 0.12), 3.6)

    # Tapered Armored Central Command Hull + Cross-Beam Bridge + Twin Heavy Outboard Droid-Cargo Pods!
    c_r = [
        ring_xz_at_y(0.0, 2.2,  21.5, 3.2, 2.4, 2.0, 0.62, 0.72),
        ring_xz_at_y(0.0, 2.4,  14.0, 5.4, 4.2, 3.6, 0.70, 0.76),
        ring_xz_at_y(0.0, 2.4, -14.5, 5.2, 4.0, 3.4, 0.74, 0.78),
    ]
    hull_objs.append(make_obj("CenterHull", bm_loft_rings(c_r, True, True), mat_olive, bevel_w=0.24))
    hull_objs.append(make_obj("CrossBeam", bm_box((0.0, -2.0, 0.0), (16.5, 6.2, 2.8)), mat_ti, bevel_w=0.18))
    # Pass 14 KT-400 Armored Supply Carrier Superstructure ("Velvet Tariff"!): bridge deck, comms mast, droid doors & turrets!
    hull_objs.append(make_obj("KT_BridgeDeck", bm_box((0.0, 4.0, 7.2), (3.8, 7.6, 1.4)), mat_olive, bevel_w=0.16))
    hull_objs.append(make_obj("KT_CommsMast", bm_cylinder_between((0.0, 1.0, 8.6), (0.0, 0.4, 13.8), 0.34, 0.12, 10), mat_ti))
    hull_objs.append(make_obj("KT_MastBar", bm_box((0.0, 0.7, 11.8), (2.4, 0.26, 0.26)), mat_ti))
    add_window_row(hull_objs, extra_objs, mat_dark, mat_win, (-2.6, 21.8, 3.2), (2.6, 21.8, 3.2), 5, 0.85, 0.6, 0.75, (0, 1, 0))
    add_window_row(hull_objs, extra_objs, mat_dark, mat_win, (-2.6, 11.8, 7.3), (2.6, 11.8, 7.3), 5, 0.75, 0.35, 0.55, (0, 1, 0))
    for rx in (-6.5, -3.5, 3.5, 6.5):
        hull_objs.append(make_obj("BeamRib", bm_box((rx, -2.0, 0.0), (0.55, 6.5, 3.1)), mat_dark, bevel_w=0.06))
    populate_trench_greebles(hull_objs, mat_ti, mat_dark, (0.0, -2.0, 3.0), (10.5, 5.2, 0.55), density=26, seed=355)
    for sx in (-1.0, 1.0):
        pod = [
            ring_xz_at_y(sx * 12.2, -0.4,  18.5, 3.4, 3.0, 2.8, 0.66, 0.72),
            ring_xz_at_y(sx * 12.2, -0.2,   4.0, 5.2, 4.2, 3.8, 0.72, 0.76),
            ring_xz_at_y(sx * 12.2, -0.2, -14.0, 5.0, 4.0, 3.6, 0.74, 0.78),
            ring_xz_at_y(sx * 12.2, -0.4, -20.5, 3.8, 3.2, 2.8, 0.78, 0.80),
        ]
        hull_objs.append(make_obj("OutboardPod", bm_loft_rings(pod, True, True), mat_olive, bevel_w=0.22))
        hull_objs.append(make_obj("PodBand", bm_box((sx * 12.2, 4.0, 3.9), (3.8, 7.5, 0.35)), mat_ochre, bevel_w=0.06))
        # Forward recessed droid-cargo bay launch shutters & glowing amber threshold!
        hull_objs.append(make_obj("PodDoorRecess", bm_box((sx * 12.2, 18.6, -0.4), (2.4, 0.45, 2.0)), mat_dark))
        for si in (-1.2, 0.0, 1.2):
            hull_objs.append(make_obj("PodShutterRib", bm_box((sx * 12.2 + si, 18.9, -0.4), (0.16, 0.25, 2.05)), mat_ti))
        extra_objs.append(make_obj("PodRunway", bm_box((sx * 12.2, 18.9, -2.1), (2.1, 0.20, 0.25)), mat_win))
        # Armored flank bulkhead ribs + dorsal weapon hardpoint blisters + twin fuel pipes!
        for py in (10.5, 2.5, -5.5, -13.5):
            hull_objs.append(make_obj("PodRib", bm_box((sx * 12.2, py, -0.2), (5.35, 0.55, 3.95)), mat_ti, bevel_w=0.08))
        hull_objs.append(make_obj("PodTurretBase", bm_ellipsoid((sx * 12.2, 11.5, 4.1), (1.8, 2.1, 1.0), 18, 8, half_top=True), mat_ti))
        hull_objs.append(make_obj("PodTurretGun", bm_cylinder_between((sx * 12.2, 12.5, 4.5), (sx * 12.2, 16.5, 4.6), 0.26, 0.16, 10), mat_dark))
        hull_objs.append(make_obj("PodVentralClamp", bm_box((sx * 12.2, -2.0, -4.4), (2.6, 8.0, 0.75)), mat_dark, bevel_w=0.10))
        add_ilm_engine_nacelle(hull_objs, extra_objs, mat_ti, mat_ti, mat_dark, mat_eng, (sx * 12.2, -21.8, -0.4), 2.7, 5.5, petals=14)
    add_ilm_engine_nacelle(hull_objs, extra_objs, mat_ti, mat_ti, mat_dark, mat_eng, (0.0, -16.0, 2.2), 2.4, 5.0, petals=14)

    bake_and_export_glb("kt400_carrier", hull_objs, extra_objs, os.path.join(out_path, "kt400_carrier.glb"), res=res)


def build_tibanna_tanker(out_path, res=2048):
    """*Tibanna-IX* Pressurized Cryo-Fuel Tanker Barge (`tibanna_tanker.glb`)."""
    reset_scene()
    hull_objs, extra_objs = [], []

    mat_tank = make_ilm_bake_material("Tib_Cryo", (0.76, 0.74, 0.68), (0.66, 0.64, 0.58), base_rough=0.34, base_metal=0.42, bevel_rad=0.14, ao_dist=6.0, panel_scale=0.14)
    mat_orange = make_ilm_bake_material("Tib_Hazard", (0.74, 0.30, 0.08), (0.60, 0.24, 0.06), base_rough=0.40, base_metal=0.26, bevel_rad=0.10, ao_dist=4.5, panel_scale=0.20)
    mat_ti = make_ilm_bake_material("Tib_Ti", (0.38, 0.41, 0.47), (0.28, 0.31, 0.36), base_rough=0.28, base_metal=0.82, bevel_rad=0.08, ao_dist=4.0, is_greeble=True)
    mat_dark = make_ilm_bake_material("Tib_Dark", (0.12, 0.13, 0.16), (0.08, 0.09, 0.11), base_rough=0.58, base_metal=0.54, bevel_rad=0.08, ao_dist=3.6, is_greeble=True)
    mat_win = make_emissive_material("Emissive_TibWin", (1.0, 0.72, 0.26), 2.8)
    mat_eng = make_emissive_material("Emissive_TibEng", (1.0, 0.44, 0.12), 3.6)

    # Exposed central industrial truss spine + forward armored tug cab + 4 COLOSSAL cryo spheres!
    hull_objs.append(make_obj("SpineCore", bm_box((0.0, 0.0, 0.0), (3.0, 22.0, 2.8)), mat_dark, bevel_w=0.18))
    for sx in (-1.0, 1.0):
        hull_objs.append(make_obj("PipeTop", bm_cylinder_between((sx * 3.4, -20.0, 3.4), (sx * 3.4, 20.0, 3.4), 0.52, 0.52, 12), mat_ti))
        hull_objs.append(make_obj("PipeBot", bm_cylinder_between((sx * 3.4, -20.0, -3.4), (sx * 3.4, 20.0, -3.4), 0.52, 0.52, 12), mat_ti))
    # Tapered Forward Tug Bridge + Sensor Mast + Proud Glowing Bridge Gallery!
    tug_r = [
        ring_xz_at_y(0.0, 0.8, 31.0, 4.2, 2.4, 2.2, 0.64, 0.72),
        ring_xz_at_y(0.0, 0.8, 25.0, 6.4, 3.8, 3.4, 0.72, 0.76),
        ring_xz_at_y(0.0, 0.6, 20.0, 6.0, 3.6, 3.2, 0.74, 0.78),
    ]
    hull_objs.append(make_obj("ForwardTug", bm_loft_rings(tug_r, True, True), mat_ti, bevel_w=0.24))
    hull_objs.append(make_obj("TugMast", bm_cylinder_between((0.0, 25.0, 4.6), (0.0, 24.5, 9.8), 0.34, 0.14, 10), mat_orange))
    add_window_row(hull_objs, extra_objs, mat_dark, mat_win, (-3.4, 31.4, 1.9), (3.4, 31.4, 1.9), 6, 0.85, 0.6, 0.75, (0, 1, 0))
    for ty in (10.2, -7.2):
        for sx in (-1.0, 1.0):
            hull_objs.append(make_obj("CryoSphere", bm_ellipsoid((sx * 7.2, ty, 0.0), (5.2, 6.4, 5.2), 32, 16), mat_tank))
            hull_objs.append(make_obj("HazardHoop", bm_cylinder_between((sx * 7.2, ty - 1.2, 0.0), (sx * 7.2, ty + 1.2, 0.0), 5.5, 5.5, 28), mat_orange, bevel_w=0.08))
            hull_objs.append(make_obj("ReliefPipe", bm_cylinder_between((sx * 7.2, ty, 5.2), (sx * 3.4, ty, 3.4), 0.42, 0.42, 10), mat_ti))
            # Pass 14 polar pressure dome valves, bolted caps & cradle struts!
            hull_objs.append(make_obj("SphereCapTop", bm_cylinder_between((sx * 7.2, ty, 4.9), (sx * 7.2, ty, 5.75), 1.45, 1.15, 18), mat_dark))
            hull_objs.append(make_obj("SphereCapBot", bm_cylinder_between((sx * 7.2, ty, -4.9), (sx * 7.2, ty, -5.75), 1.45, 1.15, 18), mat_dark))
            hull_objs.append(make_obj("CradleStrut", bm_cylinder_between((sx * 2.8, ty, 0.0), (sx * 7.2, ty, -4.8), 0.48, 0.40, 10), mat_ti))
            hull_objs.append(make_obj("CradleStrutF", bm_cylinder_between((sx * 2.8, ty + 4.8, 0.0), (sx * 7.2, ty + 5.6, 0.0), 0.42, 0.36, 10), mat_ti))
    populate_trench_greebles(hull_objs, mat_ti, mat_dark, (0.0, 1.5, 3.1), (2.4, 16.5, 0.55), density=24, seed=366)
    hull_objs.append(make_obj("AftPusher", bm_box((0.0, -23.0, 0.0), (9.6, 4.4, 5.4)), mat_ti, bevel_w=0.24))
    for ex, ez in ((-5.6, 2.4), (5.6, 2.4), (-5.6, -2.4), (5.6, -2.4)):
        add_ilm_engine_nacelle(hull_objs, extra_objs, mat_ti, mat_orange, mat_dark, mat_eng, (ex, -28.6, ez), 2.5, 5.2, petals=14)

    bake_and_export_glb("tibanna_tanker", hull_objs, extra_objs, os.path.join(out_path, "tibanna_tanker.glb"), res=res)


BUILDERS = {
    "dynamic_merchant": build_dynamic_merchant,
    "lethisk_freighter": build_lethisk_freighter,
    "class_vi_hauler": build_class_vi_hauler,
    "ministry_shuttle": build_ministry_shuttle,
    "holonet_comms": build_holonet_comms,
    "kt400_carrier": build_kt400_carrier,
    "tibanna_tanker": build_tibanna_tanker,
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
