"""
Project Redemption — Headless Blender 4.5 + AMD RX 7900 XTX HIP GPU Cycles-Baked
Physical 3D Star Wars Guided Ordnance & Space Bombs (`build_ordnance.py`)

Sculpts and Cycles-bakes 4 tactile, iconic Star Wars: Battlefront II / Empire at War /
Jedi Starfighter / Ace Combat 8 physical 3D ordnance `.glb` models into `assets/space_ships/`:
  1. `ordnance_concussion.glb` — CM-3 Homing Concussion Missile (titanium tube, crimson warhead
     band, dark sapphire optical seeker dome, 4 forward canards, 4 beveled swept cruciform tail
     fins, external avionics cable strakes, machined rocket bell + amber throat)
  2. `ordnance_proton.glb`     — PT-7 Heavy Proton Torpedo (Battlefront II / Empire at War style
     armored gunmetal chassis, 3 glowing cyan-cobalt proton containment rings + 4 recessed plasma
     slits, tapered Republic-striped nosecone, 4 heavy swept stabilizer strakes, ion-proton bell)
  3. `ordnance_cluster.glb`    — S-4 Mini-Cluster Swarm Micro-Missile (compact matte-gunmetal &
     imperial-gold hazard-banded multi-lock seeker with clipped cruciform fins)
  4. `ordnance_ion_bomb.glb`   — Heavy Orbital Ion / Seismic Torpedo-Bomb (Battlefront II Bomber
     Proton Bomb x Empire at War Heavy Ion Torpedo: octagonal warhead drum, twin electric-cyan
     capacitor coils, armored annular stabilizer shroud ring, quad fins)

Coordinate convention (matches `space_combat.rs` via glTF `export_yup=True`):
  Blender +X = Starboard (Right) -> Engine +X
  Blender +Y = Forward (Nose)    -> Engine -Z
  Blender +Z = Dorsal (Up)       -> Engine +Y
"""

import argparse
import math
import os
import sys
import time

import bmesh
import bpy
from mathutils import Euler, Matrix, Vector

SCRIPT_DIR = os.path.dirname(os.path.abspath(__file__))
if SCRIPT_DIR not in sys.path:
    sys.path.insert(0, SCRIPT_DIR)

import build_hero_ships as H


def bm_swept_fin(root_y0, root_y1, tip_y0, tip_y1, inner_r, outer_r, thick, angle_rad):
    """Creates a thick beveled trapezoidal swept missile fin rotated around the +Y fuselage axis."""
    rot_m = Matrix.Rotation(angle_rad, 4, "Y")
    ht = thick * 0.5
    ht_tip = thick * 0.28
    # Build two 4-vertex cross-sections (root and tip) and loft them cleanly
    def section(r, y_front, y_back, half_t):
        y_mid_f = y_front - (y_front - y_back) * 0.18
        y_mid_b = y_back + (y_front - y_back) * 0.14
        pts = [
            Vector((r, y_front, 0.0)),
            Vector((r, y_mid_f, half_t)),
            Vector((r, y_mid_b, half_t * 0.85)),
            Vector((r, y_back, 0.0)),
            Vector((r, y_mid_b, -half_t * 0.85)),
            Vector((r, y_mid_f, -half_t)),
        ]
        return [tuple(rot_m @ p) for p in pts]

    return H.bm_loft_rings(
        [
            section(inner_r, root_y0, root_y1, ht),
            section(outer_r, tip_y0, tip_y1, ht_tip),
        ],
        cap_start=True,
        cap_end=True,
    )


def bm_torus_collar_y(y_pos, major_r, minor_r, maj_segs=24, min_segs=10):
    """Creates an armored ring collar or containment coil encircling the +Y fuselage axis."""
    bm = bmesh.new()
    rings = []
    for i in range(maj_segs):
        a = 2.0 * math.pi * i / maj_segs
        ca, sa = math.cos(a), math.sin(a)
        ring = []
        for j in range(min_segs):
            b = 2.0 * math.pi * j / min_segs
            r = major_r + math.cos(b) * minor_r
            y = y_pos + math.sin(b) * minor_r
            ring.append(bm.verts.new(Vector((ca * r, y, sa * r))))
        rings.append(ring)
    for i in range(maj_segs):
        r0 = rings[i]
        r1 = rings[(i + 1) % maj_segs]
        for j in range(min_segs):
            jn = (j + 1) % min_segs
            bm.faces.new((r0[j], r1[j], r1[jn], r0[jn]))
    bmesh.ops.recalc_face_normals(bm, faces=bm.faces)
    return bm


def bm_shroud_ring_y(y0, y1, r_inner, r_outer, segs=24):
    """Creates a thick beveled annular stabilizer shroud around the rear fins (BF2/EaW style)."""
    bm = bmesh.new()
    rings_f_o, rings_b_o, rings_b_i, rings_f_i = [], [], [], []
    for i in range(segs):
        a = 2.0 * math.pi * i / segs
        ca, sa = math.cos(a), math.sin(a)
        rings_f_o.append(bm.verts.new(Vector((ca * r_outer, y0, sa * r_outer))))
        rings_b_o.append(bm.verts.new(Vector((ca * r_outer, y1, sa * r_outer))))
        rings_b_i.append(bm.verts.new(Vector((ca * r_inner, y1, sa * r_inner))))
        rings_f_i.append(bm.verts.new(Vector((ca * r_inner, y0, sa * r_inner))))
    for i in range(segs):
        inext = (i + 1) % segs
        bm.faces.new((rings_f_o[i], rings_f_o[inext], rings_b_o[inext], rings_b_o[i]))
        bm.faces.new((rings_b_o[i], rings_b_o[inext], rings_b_i[inext], rings_b_i[i]))
        bm.faces.new((rings_b_i[i], rings_b_i[inext], rings_f_i[inext], rings_f_i[i]))
        bm.faces.new((rings_f_i[i], rings_f_i[inext], rings_f_o[inext], rings_f_o[i]))
    bmesh.ops.recalc_face_normals(bm, faces=bm.faces)
    return bm


# ================================================================================================
# 1. CM-3 CONCUSSION MISSILE (`ordnance_concussion.glb`, ~4.4m long)
# ================================================================================================
def build_ordnance_concussion(out_path, res=1024):
    H.reset_scene()
    m_body = H.make_ilm_bake_material(
        "CM3_Body", (0.76, 0.77, 0.78), (0.64, 0.66, 0.68),
        base_rough=0.34, base_metal=0.42, bevel_rad=0.015, ao_dist=0.5,
        soot_strength=0.22, wear_profile="proud_flagship",
    )
    m_red = H.make_ilm_bake_material(
        "CM3_WarheadRed", (0.68, 0.11, 0.09), (0.52, 0.08, 0.07),
        base_rough=0.36, base_metal=0.20, bevel_rad=0.014, ao_dist=0.5,
        soot_strength=0.18, wear_profile="battle_scarred",
    )
    m_dark = H.make_ilm_bake_material(
        "CM3_Gunmetal", (0.19, 0.21, 0.24), (0.14, 0.16, 0.19),
        base_rough=0.32, base_metal=0.72, bevel_rad=0.012, ao_dist=0.5,
        soot_strength=0.30, is_greeble=True, wear_profile="battle_scarred",
    )
    m_glass = H.make_glass_material("CM3_SeekerGlass")
    m_glow = H.make_emissive_material("CM3_NozzleGlow", (1.0, 0.68, 0.22), strength=3.4)

    hull, extra = [], []

    # Multi-stepped cylindrical missile fuselage (+2.05 nose to -2.15 stern)
    hull.append(H.make_obj("CM3_NoseSection", H.bm_cylinder_between((0, 1.35, 0), (0, 2.02, 0), 0.35, 0.22, 24), m_dark, bevel_w=0.012))
    hull.append(H.make_obj("CM3_WarheadBand", H.bm_cylinder_between((0, 0.62, 0), (0, 1.36, 0), 0.38, 0.36, 24), m_red, bevel_w=0.012))
    hull.append(H.make_obj("CM3_MainTube", H.bm_cylinder_between((0, -1.65, 0), (0, 0.64, 0), 0.38, 0.38, 24), m_body, bevel_w=0.014))
    hull.append(H.make_obj("CM3_AftBand", H.bm_cylinder_between((0, -1.92, 0), (0, -1.62, 0), 0.34, 0.38, 24), m_dark, bevel_w=0.012))
    hull.append(H.make_obj("CM3_NozzleBell", H.bm_cylinder_between((0, -2.26, 0), (0, -1.90, 0), 0.31, 0.24, 24), m_dark, bevel_w=0.010))

    # Structural coupling rings & reinforcement bands
    for yc, rad, mr in [(1.36, 0.37, 0.032), (0.63, 0.39, 0.032), (-0.45, 0.39, 0.028), (-1.62, 0.38, 0.030)]:
        hull.append(H.make_obj(f"CM3_Ring_{yc:.2f}", bm_torus_collar_y(yc, rad, mr, 24, 10), m_dark))

    # Dorsal & ventral external guidance cable conduits
    for sz in (-1.0, 1.0):
        hull.append(H.make_obj(
            f"CM3_Conduit_{sz:+.0f}",
            H.bm_box((0.0, -0.35, sz * 0.40), (0.055, 1.25, 0.045)),
            m_dark, bevel_w=0.010,
        ))

    # 4 Forward Guidance Canards + 4 Swept Cruciform Tail Stabilizer Fins (45-deg X-config!)
    for i in range(4):
        ang = (i * 0.5 + 0.25) * math.pi
        hull.append(H.make_obj(
            f"CM3_Canard_{i}",
            bm_swept_fin(1.52, 1.10, 1.24, 1.06, 0.28, 0.66, 0.055, ang),
            m_dark, bevel_w=0.008,
        ))
        hull.append(H.make_obj(
            f"CM3_TailFin_{i}",
            bm_swept_fin(-0.78, -1.90, -1.52, -2.06, 0.34, 1.08, 0.075, ang),
            m_dark if i % 2 == 0 else m_red, bevel_w=0.010,
        ))

    # Glossy optical IR seeker dome + glowing amber-gold rocket motor core!
    extra.append(H.make_obj("CM3_SeekerDome", H.bm_ellipsoid((0, 2.02, 0), (0.21, 0.34, 0.21), 24, 14), m_glass))
    extra.append(H.make_obj("CM3_CoreEmissive", H.bm_cylinder_between((0, -2.28, 0), (0, -2.02, 0), 0.22, 0.18, 20), m_glow))

    H.bake_and_export_glb("ordnance_concussion", hull, extra, out_path, res=res)


# ================================================================================================
# 2. PT-7 HEAVY PROTON TORPEDO (`ordnance_proton.glb`, ~5.5m long — BF2 / Empire at War Icon!)
# ================================================================================================
def build_ordnance_proton(out_path, res=1024):
    H.reset_scene()
    m_armor = H.make_ilm_bake_material(
        "PT7_Armor", (0.28, 0.32, 0.38), (0.20, 0.24, 0.30),
        base_rough=0.34, base_metal=0.62, bevel_rad=0.016, ao_dist=0.6,
        soot_strength=0.25, wear_profile="proud_flagship",
    )
    m_nose = H.make_ilm_bake_material(
        "PT7_Titanium", (0.76, 0.78, 0.82), (0.62, 0.65, 0.70),
        base_rough=0.30, base_metal=0.58, bevel_rad=0.014, ao_dist=0.6,
        soot_strength=0.18, wear_profile="proud_flagship",
    )
    m_stripe = H.make_ilm_bake_material(
        "PT7_RepBlue", (0.14, 0.42, 0.76), (0.10, 0.30, 0.58),
        base_rough=0.36, base_metal=0.22, bevel_rad=0.014, ao_dist=0.5,
        soot_strength=0.18, wear_profile="proud_flagship",
    )
    m_proton = H.make_emissive_material("PT7_ProtonPlasma", (0.34, 0.90, 1.0), strength=4.2)
    m_core_hot = H.make_emissive_material("PT7_CoreWhite", (0.78, 0.98, 1.0), strength=4.6)

    hull, extra = [], []

    # Heavy multi-stage torpedo fuselage (+2.80 nose to -2.65 stern)
    hull.append(H.make_obj("PT7_WarheadTip", H.bm_cylinder_between((0, 1.95, 0), (0, 2.75, 0), 0.44, 0.14, 24), m_nose, bevel_w=0.012))
    hull.append(H.make_obj("PT7_Probe", H.bm_cylinder_between((0, 2.72, 0), (0, 3.02, 0), 0.08, 0.03, 14), m_armor))
    hull.append(H.make_obj("PT7_CollarFront", H.bm_cylinder_between((0, 1.25, 0), (0, 1.98, 0), 0.50, 0.44, 24), m_stripe, bevel_w=0.014))
    hull.append(H.make_obj("PT7_CoreHull", H.bm_cylinder_between((0, -1.65, 0), (0, 1.28, 0), 0.46, 0.46, 24), m_armor, bevel_w=0.014))
    hull.append(H.make_obj("PT7_AftCasing", H.bm_cylinder_between((0, -2.35, 0), (0, -1.60, 0), 0.50, 0.50, 24), m_armor, bevel_w=0.014))
    hull.append(H.make_obj("PT7_IonBell", H.bm_cylinder_between((0, -2.76, 0), (0, -2.30, 0), 0.44, 0.34, 24), m_armor, bevel_w=0.012))

    # 4 Longitudinal Armored Containment Ribs framing glowing proton viewport slits!
    for i in range(4):
        ang = i * 0.5 * math.pi
        ca, sa = math.cos(ang), math.sin(ang)
        hull.append(H.make_obj(
            f"PT7_Rib_{i}",
            H.bm_box((ca * 0.50, -0.18, sa * 0.50), (0.09, 1.48, 0.09), rot=(0.0, ang, 0.0)),
            m_armor, bevel_w=0.012,
        ))
        # Glowing cyan proton plasma slit between ribs!
        ang_s = (i * 0.5 + 0.25) * math.pi
        cs, ss = math.cos(ang_s), math.sin(ang_s)
        extra.append(H.make_obj(
            f"PT7_Slit_{i}",
            H.bm_box((cs * 0.465, -0.18, ss * 0.465), (0.045, 1.22, 0.045), rot=(0.0, ang_s, 0.0)),
            m_proton,
        ))

    # 3 Iconic BF2 / Empire at War Glowing Proton Containment Rings + Armored Flanking Collars!
    for yc in (0.78, -0.18, -1.14):
        extra.append(H.make_obj(f"PT7_GlowCoil_{yc:.2f}", bm_torus_collar_y(yc, 0.48, 0.045, 24, 10), m_proton))
        hull.append(H.make_obj(f"PT7_GuardF_{yc:.2f}", bm_torus_collar_y(yc + 0.10, 0.51, 0.032, 24, 10), m_nose))
        hull.append(H.make_obj(f"PT7_GuardB_{yc:.2f}", bm_torus_collar_y(yc - 0.10, 0.51, 0.032, 24, 10), m_nose))

    # 4 Heavy Swept Beveled Stabilizer Strakes + Armored Tip Pods
    for i in range(4):
        ang = (i * 0.5 + 0.25) * math.pi
        hull.append(H.make_obj(
            f"PT7_Fin_{i}",
            bm_swept_fin(-0.95, -2.35, -1.78, -2.54, 0.46, 1.38, 0.11, ang),
            m_armor, bevel_w=0.012,
        ))
        ca, sa = math.cos(ang), math.sin(ang)
        hull.append(H.make_obj(
            f"PT7_TipPod_{i}",
            H.bm_cylinder_between((ca * 1.36, -2.52, sa * 1.36), (ca * 1.36, -1.68, sa * 1.36), 0.075, 0.055, 12),
            m_stripe,
        ))

    # Blazing Proton Ion Thruster Core
    extra.append(H.make_obj("PT7_EngineCore", H.bm_cylinder_between((0, -2.79, 0), (0, -2.42, 0), 0.34, 0.28, 20), m_core_hot))

    H.bake_and_export_glb("ordnance_proton", hull, extra, out_path, res=res)


# ================================================================================================
# 3. S-4 MINI-CLUSTER SWARM MICRO-MISSILE (`ordnance_cluster.glb`, ~3.4m long)
# ================================================================================================
def build_ordnance_cluster(out_path, res=1024):
    H.reset_scene()
    m_char = H.make_ilm_bake_material(
        "CL4_Charcoal", (0.20, 0.21, 0.24), (0.14, 0.15, 0.18),
        base_rough=0.38, base_metal=0.64, bevel_rad=0.012, ao_dist=0.4,
        soot_strength=0.28, wear_profile="battle_scarred",
    )
    m_gold = H.make_ilm_bake_material(
        "CL4_GoldBand", (0.86, 0.62, 0.14), (0.68, 0.46, 0.10),
        base_rough=0.32, base_metal=0.35, bevel_rad=0.012, ao_dist=0.4,
        soot_strength=0.18, wear_profile="battle_scarred",
    )
    m_glass = H.make_glass_material("CL4_Seeker")
    m_glow = H.make_emissive_material("CL4_Thruster", (1.0, 0.78, 0.24), strength=3.6)

    hull, extra = [], []
    hull.append(H.make_obj("CL4_NoseCone", H.bm_cylinder_between((0, 0.96, 0), (0, 1.56, 0), 0.28, 0.16, 20), m_char, bevel_w=0.010))
    hull.append(H.make_obj("CL4_GoldCollar", H.bm_cylinder_between((0, 0.42, 0), (0, 0.98, 0), 0.31, 0.29, 20), m_gold, bevel_w=0.010))
    hull.append(H.make_obj("CL4_Tube", H.bm_cylinder_between((0, -1.42, 0), (0, 0.44, 0), 0.30, 0.30, 20), m_char, bevel_w=0.010))
    hull.append(H.make_obj("CL4_Nozzle", H.bm_cylinder_between((0, -1.74, 0), (0, -1.40, 0), 0.26, 0.20, 20), m_char, bevel_w=0.008))
    hull.append(H.make_obj("CL4_MidRing", bm_torus_collar_y(-0.35, 0.31, 0.028, 20, 8), m_gold))

    for i in range(4):
        ang = (i * 0.5 + 0.25) * math.pi
        hull.append(H.make_obj(
            f"CL4_Fin_{i}",
            bm_swept_fin(-0.48, -1.45, -1.04, -1.62, 0.27, 0.86, 0.065, ang),
            m_gold if i % 2 == 0 else m_char, bevel_w=0.008,
        ))
    extra.append(H.make_obj("CL4_Dome", H.bm_ellipsoid((0, 1.56, 0), (0.155, 0.24, 0.155), 20, 12), m_glass))
    extra.append(H.make_obj("CL4_Burn", H.bm_cylinder_between((0, -1.76, 0), (0, -1.52, 0), 0.19, 0.15, 16), m_glow))

    H.bake_and_export_glb("ordnance_cluster", hull, extra, out_path, res=res)


# ================================================================================================
# 4. HEAVY ORBITAL ION / PROTON SPACE BOMB-TORPEDO (`ordnance_ion_bomb.glb`, ~4.8m long)
# ================================================================================================
def build_ordnance_ion_bomb(out_path, res=1024):
    H.reset_scene()
    m_steel = H.make_ilm_bake_material(
        "ION_Armor", (0.24, 0.28, 0.34), (0.16, 0.20, 0.26),
        base_rough=0.34, base_metal=0.68, bevel_rad=0.018, ao_dist=0.65,
        soot_strength=0.26, wear_profile="battle_scarred",
    )
    m_trim = H.make_ilm_bake_material(
        "ION_LightSteel", (0.64, 0.68, 0.74), (0.50, 0.54, 0.60),
        base_rough=0.32, base_metal=0.52, bevel_rad=0.016, ao_dist=0.55,
        soot_strength=0.22, wear_profile="proud_flagship",
    )
    m_arc = H.make_emissive_material("ION_ArcCyan", (0.22, 0.92, 1.0), strength=4.4)

    hull, extra = [], []

    # Heavy faceted BF2 Bomber / Empire at War Ion Bomb-Torpedo octagonal warhead drum
    hull.append(H.make_obj("ION_NoseCap", H.bm_cylinder_between((0, 1.65, 0), (0, 2.38, 0), 0.56, 0.22, 12), m_trim, bevel_w=0.016))
    hull.append(H.make_obj("ION_WarheadDrum", H.bm_cylinder_between((0, -0.55, 0), (0, 1.68, 0), 0.62, 0.58, 12), m_steel, bevel_w=0.018))
    hull.append(H.make_obj("ION_TailCone", H.bm_cylinder_between((0, -2.05, 0), (0, -0.52, 0), 0.38, 0.60, 12), m_steel, bevel_w=0.016))
    hull.append(H.make_obj("ION_Nozzle", H.bm_cylinder_between((0, -2.42, 0), (0, -2.02, 0), 0.34, 0.26, 20), m_trim, bevel_w=0.010))

    # Twin recessed electric-cyan ion discharge capacitor coils + armored collars
    for yc in (1.05, 0.15):
        extra.append(H.make_obj(f"ION_Coil_{yc:.2f}", bm_torus_collar_y(yc, 0.61, 0.065, 24, 10), m_arc))
        hull.append(H.make_obj(f"ION_GuardA_{yc:.2f}", bm_torus_collar_y(yc + 0.14, 0.64, 0.042, 16, 8), m_trim))
        hull.append(H.make_obj(f"ION_GuardB_{yc:.2f}", bm_torus_collar_y(yc - 0.14, 0.64, 0.042, 16, 8), m_trim))

    # Iconic BF2 Space-Bomb Annular Stabilizer Shroud Ring bridged by 4 armored fins!
    hull.append(H.make_obj("ION_ShroudRing", bm_shroud_ring_y(-1.35, -2.18, 0.94, 1.08, 24), m_steel, bevel_w=0.014))
    for i in range(4):
        ang = i * 0.5 * math.pi
        hull.append(H.make_obj(
            f"ION_Fin_{i}",
            bm_swept_fin(-0.75, -2.16, -1.35, -2.18, 0.36, 1.04, 0.10, ang),
            m_trim, bevel_w=0.010,
        ))
    extra.append(H.make_obj("ION_NoseEmitter", H.bm_ellipsoid((0, 2.38, 0), (0.20, 0.20, 0.20), 16, 10), m_arc))
    extra.append(H.make_obj("ION_Core", H.bm_cylinder_between((0, -2.44, 0), (0, -2.12, 0), 0.28, 0.22, 16), m_arc))

    H.bake_and_export_glb("ordnance_ion_bomb", hull, extra, out_path, res=res)


BUILDERS = {
    "ordnance_concussion": build_ordnance_concussion,
    "ordnance_proton": build_ordnance_proton,
    "ordnance_cluster": build_ordnance_cluster,
    "ordnance_ion_bomb": build_ordnance_ion_bomb,
}


def main():
    argv = sys.argv[sys.argv.index("--") + 1:] if "--" in sys.argv else []
    ap = argparse.ArgumentParser()
    ap.add_argument("--out", required=True)
    ap.add_argument("--res", type=int, default=1024)
    ap.add_argument("--items", default="all")
    args = ap.parse_args(argv)

    os.makedirs(args.out, exist_ok=True)
    targets = list(BUILDERS.keys()) if args.items == "all" else [s.strip() for s in args.items.split(",") if s.strip()]
    t_all = time.time()
    for name in targets:
        fn = BUILDERS[name]
        out_path = os.path.join(args.out, f"{name}.glb")
        fn(out_path, res=args.res)
    print(f"[DONE] Baked {len(targets)} physical PBR Star Wars ordnance models in {time.time() - t_all:.1f}s")


if __name__ == "__main__":
    main()
