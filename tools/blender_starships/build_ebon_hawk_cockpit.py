"""
Project Redemption — Headless Blender 4.5 + AMD RX 7900 XTX HIP GPU Cycles-Baked
Photoreal 2-Seat Ebon Hawk Flight Deck & Articulated Pilot Controls Studio (`build_ebon_hawk_cockpit.py`)

Builds 4 clean-room, high-poly beveled PBR `.glb` assets in `assets/space_ships/`:
  1. `ebon_hawk_cockpit.glb` — Asymmetric 2-seat *Ebon Hawk* / *Millennium Falcon* Corellian flight deck:
       * Pilot seated in STARBOARD (Right) pilot station `(0, 0, 0)` (own backrest omitted to never clip camera!)
       * Fully sculpted LEFT (Port) co-pilot bucket seat (`x = -1.10`) in stitched weathered leather,
         winged headrest, hydraulic column, shoulder harness & padded armrests — visible when looking LEFT!
       * Wide asymmetric radial *Millennium Falcon* x *Ebon Hawk* steel canopy dome centered at `x = -0.55`
         with bolted beveled ribs, overhead Corellian toggle-switch bank with protective switch cages,
         braided hydraulic conduits, padded glare-shield, shared center throttle/hyperdrive pedestal,
         recessed OT targeting computer CRT hood, central 3D Star Wars radar emitter ring,
         starboard 3D Planet+Moon System Map holo-projector, port co-pilot yoke & console,
         and asymmetrically offset weathered crimson-grey exterior *Ebon Hawk* forward bow mandibles + cannons!
  2. `ebon_hawk_yoke.glb` — High-poly beveled Corellian V-swept dual-grip flight yoke with knurled grips,
       crimson-brass Corellian horn hub, steering column, and contoured thumb fire triggers.
  3. `pilot_arm_r.glb` — Sculpted right forearm & stitched dark-leather tactical flight glove (curled fingers
       & thumb gripping the starboard yoke handle; wrist origin at `(0, 0, 0)` in Blender/+Engine space).
  4. `pilot_arm_l.glb` — Sculpted left forearm & stitched dark-leather tactical flight glove (smoothly blends
       between the port yoke grip and the center-console sliding throttle lever).

Coordinate convention (100% aligned with `space_combat.rs` via glTF `export_yup=True`):
  Blender +X = Engine +X (Starboard / Right)
  Blender +Y = Engine -Z (Forward / Nose)
  Blender +Z = Engine +Y (Up / Dorsal)

Usage:
  "C:/Program Files/Blender Foundation/Blender 4.5/blender.exe" --background --python tools/blender_starships/build_ebon_hawk_cockpit.py -- --out assets/space_ships --res 2048
"""

import argparse
import math
import os
import sys
import time

SCRIPT_DIR = os.path.dirname(os.path.abspath(__file__))
if SCRIPT_DIR not in sys.path:
    sys.path.insert(0, SCRIPT_DIR)

import bmesh
import bpy
from mathutils import Euler, Matrix, Vector

from build_hero_ships import (
    apply_all_modifiers,
    bake_and_export_glb,
    bm_box,
    bm_cylinder_between,
    bm_ellipsoid,
    bm_loft_rings,
    make_emissive_material,
    make_obj,
    reset_scene,
    srgb_to_lin,
)


# ================================================================================================
# 1. CLOSE-UP COCKPIT CYCLES PBR MATERIALS (FINE BRUSHED TITANIUM, LEATHER, ANODIZED STEEL, ENAMEL)
# ================================================================================================

def e2b(x, y, z):
    """Converts Engine cockpit local `(ex, ey, ez)` -> Blender `(bx, by, bz)` (`by = -ez, bz = ey`)."""
    return Vector((x, -z, y))


def make_cockpit_pbr_mat(
    name,
    base_rgb,
    alt_rgb,
    rough=0.44,
    metal=0.25,
    bevel_rad=0.008,
    ao_dist=0.35,
    grain_scale=18.0,
    bump_str=0.14,
    wear_amt=0.16,
    crevice_dark=0.58,
):
    """Close-up Cycles PBR material calibrated for 0.3m-2.0m cockpit viewing distance."""
    mat = bpy.data.materials.new(name)
    mat.use_nodes = True
    nt = mat.node_tree
    nt.nodes.clear()

    out = nt.nodes.new("ShaderNodeOutputMaterial")
    bsdf = nt.nodes.new("ShaderNodeBsdfPrincipled")
    nt.links.new(bsdf.outputs["BSDF"], out.inputs["Surface"])

    tex_coord = nt.nodes.new("ShaderNodeTexCoord")
    geom = nt.nodes.new("ShaderNodeNewGeometry")

    # Ray-traced close-range Ambient Occlusion (pools darkly in switch recesses, leather seams & dash corners!)
    ao = nt.nodes.new("ShaderNodeAmbientOcclusion")
    ao.name = "ILM_AO"
    ao.samples = 16
    ao.inputs["Distance"].default_value = ao_dist

    # Fine multi-scale brushed/grain noise
    n1 = nt.nodes.new("ShaderNodeTexNoise")
    n1.inputs["Scale"].default_value = grain_scale
    n1.inputs["Detail"].default_value = 9.0
    n1.inputs["Roughness"].default_value = 0.62
    nt.links.new(tex_coord.outputs["Object"], n1.inputs["Vector"])

    n2 = nt.nodes.new("ShaderNodeTexNoise")
    n2.inputs["Scale"].default_value = grain_scale * 3.8
    n2.inputs["Detail"].default_value = 6.0
    n2.inputs["Roughness"].default_value = 0.55
    nt.links.new(tex_coord.outputs["Object"], n2.inputs["Vector"])

    # Base vs Alt fine material variation
    col_mix = nt.nodes.new("ShaderNodeMix")
    col_mix.data_type = "RGBA"
    col_mix.inputs["A"].default_value = (*srgb_to_lin(base_rgb), 1.0)
    col_mix.inputs["B"].default_value = (*srgb_to_lin(alt_rgb), 1.0)
    nt.links.new(n1.outputs["Fac"], col_mix.inputs["Factor"])

    # Crevice grime darkening driven by close-range AO
    inv_ao = nt.nodes.new("ShaderNodeMath")
    inv_ao.operation = "SUBTRACT"
    inv_ao.use_clamp = True
    inv_ao.inputs[0].default_value = 1.0
    nt.links.new(ao.outputs["AO"], inv_ao.inputs[1])

    crev_pow = nt.nodes.new("ShaderNodeMath")
    crev_pow.operation = "MULTIPLY"
    crev_pow.use_clamp = True
    crev_pow.inputs[1].default_value = crevice_dark
    nt.links.new(inv_ao.outputs[0], crev_pow.inputs[0])

    crev_mix = nt.nodes.new("ShaderNodeMix")
    crev_mix.data_type = "RGBA"
    crev_mix.inputs["B"].default_value = (*srgb_to_lin((0.035, 0.036, 0.040)), 1.0)
    nt.links.new(crev_pow.outputs[0], crev_mix.inputs["Factor"])
    nt.links.new(col_mix.outputs["Result"], crev_mix.inputs["A"])

    # Subtle edge highlight / metallic wear along sharp convex bevel edges
    pt_rng = nt.nodes.new("ShaderNodeMapRange")
    pt_rng.clamp = True
    pt_rng.inputs["From Min"].default_value = 0.515
    pt_rng.inputs["From Max"].default_value = 0.575
    pt_rng.inputs["To Min"].default_value = 0.0
    pt_rng.inputs["To Max"].default_value = wear_amt
    nt.links.new(geom.outputs["Pointiness"], pt_rng.inputs["Value"])

    wear_fac = nt.nodes.new("ShaderNodeMath")
    wear_fac.operation = "MULTIPLY"
    wear_fac.use_clamp = True
    nt.links.new(pt_rng.outputs["Result"], wear_fac.inputs[0])
    nt.links.new(n2.outputs["Fac"], wear_fac.inputs[1])

    albedo = nt.nodes.new("ShaderNodeMix")
    albedo.name = "ILM_ALBEDO"
    albedo.data_type = "RGBA"
    albedo.inputs["B"].default_value = (*srgb_to_lin((0.68, 0.71, 0.76)), 1.0)
    nt.links.new(wear_fac.outputs[0], albedo.inputs["Factor"])
    nt.links.new(crev_mix.outputs["Result"], albedo.inputs["A"])
    nt.links.new(albedo.outputs["Result"], bsdf.inputs["Base Color"])

    # Roughness with subtle breakup + shiny worn edges + matte oiled crevices
    r_rng = nt.nodes.new("ShaderNodeMapRange")
    r_rng.clamp = True
    r_rng.inputs["From Min"].default_value = 0.25
    r_rng.inputs["From Max"].default_value = 0.75
    r_rng.inputs["To Min"].default_value = max(0.08, rough - 0.10)
    r_rng.inputs["To Max"].default_value = min(0.94, rough + 0.12)
    nt.links.new(n1.outputs["Fac"], r_rng.inputs["Value"])

    r_crev = nt.nodes.new("ShaderNodeMix")
    r_crev.data_type = "FLOAT"
    r_crev.inputs["B"].default_value = 0.90
    nt.links.new(crev_pow.outputs[0], r_crev.inputs["Factor"])
    nt.links.new(r_rng.outputs["Result"], r_crev.inputs["A"])

    r_out = nt.nodes.new("ShaderNodeMix")
    r_out.name = "ILM_ROUGH"
    r_out.data_type = "FLOAT"
    r_out.inputs["B"].default_value = 0.22
    nt.links.new(wear_fac.outputs[0], r_out.inputs["Factor"])
    nt.links.new(r_crev.outputs["Result"], r_out.inputs["A"])
    nt.links.new(r_out.outputs["Result"], bsdf.inputs["Roughness"])

    # Metallic
    m_base = nt.nodes.new("ShaderNodeMix")
    m_base.data_type = "FLOAT"
    m_base.inputs["A"].default_value = metal
    m_base.inputs["B"].default_value = 0.04
    nt.links.new(crev_pow.outputs[0], m_base.inputs["Factor"])

    m_out = nt.nodes.new("ShaderNodeMix")
    m_out.name = "ILM_METAL"
    m_out.data_type = "FLOAT"
    m_out.inputs["B"].default_value = 0.85
    nt.links.new(wear_fac.outputs[0], m_out.inputs["Factor"])
    nt.links.new(m_base.outputs["Result"], m_out.inputs["A"])
    nt.links.new(m_out.outputs["Result"], bsdf.inputs["Metallic"])

    # Ray-traced Cycles ShaderNodeBevel + fine micro-bump -> Tangent Normal
    bev = nt.nodes.new("ShaderNodeBevel")
    bev.samples = 8
    bev.inputs["Radius"].default_value = bevel_rad

    bmp = nt.nodes.new("ShaderNodeBump")
    bmp.inputs["Strength"].default_value = bump_str
    bmp.inputs["Distance"].default_value = 0.004
    nt.links.new(n2.outputs["Fac"], bmp.inputs["Height"])
    nt.links.new(bev.outputs["Normal"], bmp.inputs["Normal"])
    nt.links.new(bmp.outputs["Normal"], bsdf.inputs["Normal"])

    return mat


def make_cockpit_palette():
    return {
        # Structural brushed Corellian titanium-gunmetal canopy struts & frame
        "strut": make_cockpit_pbr_mat(
            "Cockpit_StrutTi", (0.34, 0.37, 0.42), (0.26, 0.29, 0.34),
            rough=0.38, metal=0.68, bevel_rad=0.010, ao_dist=0.45, grain_scale=14.0, bump_str=0.14, wear_amt=0.26,
        ),
        # Matte anti-glare charcoal flight deck console & glare-shield steel
        "dash": make_cockpit_pbr_mat(
            "Cockpit_DashMatte", (0.14, 0.155, 0.18), (0.10, 0.11, 0.13),
            rough=0.58, metal=0.30, bevel_rad=0.006, ao_dist=0.32, grain_scale=24.0, bump_str=0.12, wear_amt=0.14,
        ),
        # Warm Corellian grey-beige interior bulkhead & padded acoustic panels (Ebon Hawk 003ebo!)
        "bulkhead": make_cockpit_pbr_mat(
            "Cockpit_CorellianBulkhead", (0.50, 0.48, 0.44), (0.40, 0.38, 0.35),
            rough=0.56, metal=0.18, bevel_rad=0.009, ao_dist=0.48, grain_scale=10.0, bump_str=0.16, wear_amt=0.18,
        ),
        # Ebon Hawk signature weathered crimson-oxide trim & exterior bow stripes
        "crimson": make_cockpit_pbr_mat(
            "Cockpit_EbonCrimson", (0.54, 0.14, 0.12), (0.40, 0.10, 0.09),
            rough=0.46, metal=0.22, bevel_rad=0.008, ao_dist=0.40, grain_scale=12.0, bump_str=0.15, wear_amt=0.24,
        ),
        # Weathered Corellian exterior hull armor (warm off-white/grey bow mandibles)
        "ext_hull": make_cockpit_pbr_mat(
            "Cockpit_ExtHull", (0.64, 0.62, 0.57), (0.50, 0.48, 0.44),
            rough=0.48, metal=0.28, bevel_rad=0.018, ao_dist=0.75, grain_scale=4.5, bump_str=0.22, wear_amt=0.28,
        ),
        # Stitched weathered dark espresso-brown leather (left co-pilot seat, padded glare lip, armrest bolsters)
        "leather": make_cockpit_pbr_mat(
            "Cockpit_SeatLeather", (0.20, 0.125, 0.088), (0.13, 0.080, 0.056),
            rough=0.54, metal=0.02, bevel_rad=0.007, ao_dist=0.30, grain_scale=36.0, bump_str=0.22, wear_amt=0.08,
        ),
        # Dark charcoal padded headrest & acoustic wall leather
        "pad_dark": make_cockpit_pbr_mat(
            "Cockpit_DarkPad", (0.16, 0.15, 0.145), (0.11, 0.105, 0.10),
            rough=0.68, metal=0.03, bevel_rad=0.007, ao_dist=0.32, grain_scale=30.0, bump_str=0.20, wear_amt=0.05,
        ),
        # Machined brushed aluminum / chrome (switch guards, bolts, rotary knobs, hyperdrive levers, collars)
        "chrome": make_cockpit_pbr_mat(
            "Cockpit_BrushedAlum", (0.76, 0.78, 0.82), (0.62, 0.65, 0.70),
            rough=0.24, metal=0.88, bevel_rad=0.004, ao_dist=0.22, grain_scale=32.0, bump_str=0.08, wear_amt=0.10,
        ),
        # Warm brushed Corellian brass / bronze (3D radar emitter ring, System Map emitter claws, medallion)
        "brass": make_cockpit_pbr_mat(
            "Cockpit_CorellianBrass", (0.76, 0.56, 0.28), (0.58, 0.40, 0.19),
            rough=0.30, metal=0.84, bevel_rad=0.004, ao_dist=0.25, grain_scale=28.0, bump_str=0.10, wear_amt=0.12,
        ),
        # Ribbed dark rubberized hoses, braided conduits & yoke grip wrap
        "rubber": make_cockpit_pbr_mat(
            "Cockpit_RubberConduit", (0.085, 0.090, 0.100), (0.055, 0.060, 0.068),
            rough=0.76, metal=0.06, bevel_rad=0.004, ao_dist=0.24, grain_scale=44.0, bump_str=0.24, wear_amt=0.04,
        ),
        # Dark tactical flight glove leather (pilot hands!)
        "glove": make_cockpit_pbr_mat(
            "Pilot_TacticalGlove", (0.13, 0.115, 0.105), (0.085, 0.075, 0.070),
            rough=0.52, metal=0.04, bevel_rad=0.004, ao_dist=0.18, grain_scale=48.0, bump_str=0.20, wear_amt=0.08,
        ),
        # Pilot Corellian jacket / Jedi flight sleeve (warm dark slate-brown woven fabric)
        "sleeve": make_cockpit_pbr_mat(
            "Pilot_JacketSleeve", (0.24, 0.19, 0.15), (0.17, 0.13, 0.10),
            rough=0.78, metal=0.02, bevel_rad=0.005, ao_dist=0.22, grain_scale=42.0, bump_str=0.24, wear_amt=0.04,
        ),
        # Recessed matte CRT / display screen glass cavity
        "crt_well": make_cockpit_pbr_mat(
            "Cockpit_CrtWell", (0.020, 0.028, 0.034), (0.012, 0.018, 0.022),
            rough=0.18, metal=0.10, bevel_rad=0.003, ao_dist=0.18, grain_scale=20.0, bump_str=0.04, wear_amt=0.0,
        ),
    }


def bm_tube_path(pts, radius, segs=12, cap=True):
    """Sweeps a smooth circular tube along a 3D polyline `pts`."""
    rings = []
    for i, p in enumerate(pts):
        p = Vector(p)
        if i == 0:
            t = (Vector(pts[1]) - p).normalized()
        elif i == len(pts) - 1:
            t = (p - Vector(pts[-2])).normalized()
        else:
            t = (Vector(pts[i + 1]) - Vector(pts[i - 1])).normalized()
        ref = Vector((0, 0, 1)) if abs(t.z) < 0.9 else Vector((1, 0, 0))
        u = t.cross(ref).normalized()
        v = t.cross(u).normalized()
        ring = []
        for s in range(segs):
            a = 2.0 * math.pi * s / segs
            ring.append(p + (u * math.cos(a) + v * math.sin(a)) * radius)
        rings.append(ring)
    return bm_loft_rings(rings, cap_start=cap, cap_end=cap)


def add_box_e(hull_objs, name, center_e, half_size_e, rot_e=(0.0, 0.0, 0.0), mat=None, bevel_w=0.005):
    """Adds a beveled box specified in Engine cockpit coords `(ex, ey, ez)` with Euler `(pitch_x, yaw_y, roll_z)`."""
    # Convert Engine rotation -> Blender rotation carefully via basis matrix
    # Engine: X_e = X_b, Y_e = Z_b, Z_e = -Y_b
    ex_m = Euler((rot_e[0], rot_e[1], rot_e[2]), "YXZ").to_matrix()
    # Map Engine basis vectors to Blender basis vectors
    def v_e2b(v):
        return Vector((v.x, -v.z, v.y))

    bx_axis = v_e2b(ex_m @ Vector((1, 0, 0)))
    by_axis = v_e2b(ex_m @ Vector((0, 0, -1)))
    bz_axis = v_e2b(ex_m @ Vector((0, 1, 0)))
    rot_b = Matrix((
        (bx_axis.x, by_axis.x, bz_axis.x, 0.0),
        (bx_axis.y, by_axis.y, bz_axis.y, 0.0),
        (bx_axis.z, by_axis.z, bz_axis.z, 0.0),
        (0.0, 0.0, 0.0, 1.0),
    ))
    bm = bmesh.new()
    bmesh.ops.create_cube(bm, size=2.0)
    scale_m = Matrix.Diagonal((half_size_e[0], half_size_e[2], half_size_e[1], 1.0))
    xf = Matrix.Translation(e2b(*center_e)) @ rot_b @ scale_m
    bmesh.ops.transform(bm, matrix=xf, verts=bm.verts)
    obj = make_obj(name, bm, mat, smooth=True, bevel_w=bevel_w, bevel_seg=2)
    hull_objs.append(obj)
    return obj


def add_cyl_e(hull_objs, name, p0_e, p1_e, r0, r1=None, segs=16, mat=None, bevel_w=0.0):
    if r1 is None:
        r1 = r0
    bm = bm_cylinder_between(e2b(*p0_e), e2b(*p1_e), r0, r1, segs=segs, cap=True)
    obj = make_obj(name, bm, mat, smooth=True, bevel_w=bevel_w, bevel_seg=2)
    hull_objs.append(obj)
    return obj


# ================================================================================================
# 2. ASSET 1: PHOTOREAL 2-SEAT EBON HAWK FLIGHT DECK (`ebon_hawk_cockpit.glb`)
# ================================================================================================

def build_ebon_hawk_cockpit(out_path, res=2048):
    reset_scene()
    pal = make_cockpit_palette()
    hull_objs = []
    extra_objs = []

    # Subtle glowing indicator lamps baked as separate emissive meshes (never block AO!)
    em_cyan = make_emissive_material("Em_Cyan", (0.20, 0.88, 1.0), 2.4)
    em_amber = make_emissive_material("Em_Amber", (1.0, 0.64, 0.16), 2.4)
    em_green = make_emissive_material("Em_Green", (0.22, 0.96, 0.46), 2.1)
    em_red = make_emissive_material("Em_Red", (1.0, 0.18, 0.14), 2.3)
    em_ivory = make_emissive_material("Em_Ivory", (0.96, 0.90, 0.72), 1.9)

    CX = -0.55  # Flight-deck centerline between Starboard Pilot (x=0.00) & Port Co-Pilot (x=-1.10)!

    # --------------------------------------------------------------------------------------------
    # A. WIDE ASYMMETRIC RADIAL MILLENNIUM FALCON x EBON HAWK CONICAL CANOPY DOME
    # --------------------------------------------------------------------------------------------
    # Forward nose glazing hoop centered at (CX, +0.06, -1.68), wide rx=1.44, ry=0.72 so pilot at x=0
    # gets an unobstructed panoramic windscreen with authentic right-hand sidewall & huge port sweep!
    def canopy_ring_pt(z_e, rx, ry, cy, ang_deg):
        a = math.radians(ang_deg)
        return (CX + math.cos(a) * rx, cy + math.sin(a) * ry, z_e)

    # 1. Forward octagonal-circular canopy nose ring (beveled heavy titanium frame)
    n_hoop = 28
    for i in range(n_hoop):
        a0 = -28.0 + (236.0 * i / n_hoop)
        a1 = -28.0 + (236.0 * (i + 1) / n_hoop)
        p0 = canopy_ring_pt(-1.68, 1.44, 0.72, 0.04, a0)
        p1 = canopy_ring_pt(-1.68, 1.44, 0.72, 0.04, a1)
        add_cyl_e(hull_objs, f"FwdHoop_{i}", p0, p1, 0.036, 0.036, segs=10, mat=pal["strut"])

    # 2. Mid-cockpit primary structural bulkhead arch (frames pilot & co-pilot!)
    for i in range(n_hoop):
        a0 = -32.0 + (244.0 * i / n_hoop)
        a1 = -32.0 + (244.0 * (i + 1) / n_hoop)
        p0 = canopy_ring_pt(-0.34, 1.50, 0.82, 0.02, a0)
        p1 = canopy_ring_pt(-0.34, 1.50, 0.82, 0.02, a1)
        add_cyl_e(hull_objs, f"MidArch_{i}", p0, p1, 0.048, 0.048, segs=12, mat=pal["strut"])

    # 3. Aft cabin enclosure shell behind both seats (so looking left/back reveals real ship bulkhead!)
    for i in range(24):
        a0 = -38.0 + (256.0 * i / 24)
        a1 = -38.0 + (256.0 * (i + 1) / 24)
        p0 = canopy_ring_pt(0.76, 1.56, 0.88, 0.00, a0)
        p1 = canopy_ring_pt(0.76, 1.56, 0.88, 0.00, a1)
        add_cyl_e(hull_objs, f"AftArch_{i}", p0, p1, 0.056, 0.056, segs=12, mat=pal["bulkhead"])

    # 4. Iconic Radial Millennium Falcon x Ebon Hawk Canopy Struts (with bolted outer flanges & inner conduits!)
    # Angles carefully chosen so pilot's forward combat view (x=0.0, y=0.0) stays crystal-clear!
    strut_specs = [
        (-16.0, 0.038, True),   # Far starboard lower window sill rail
        (24.0,  0.036, True),   # Starboard A-pillar (classic right-hand angled canopy frame!)
        (68.0,  0.028, False),  # Upper center-right radial rib (high above sightline)
        (112.0, 0.028, False),  # Upper center-left radial rib (above left co-pilot)
        (156.0, 0.036, True),   # Port A-pillar (frames far left canopy when looking left!)
        (196.0, 0.038, True),   # Far port lower sill rail
    ]
    for idx, (ang, rad, has_conduit) in enumerate(strut_specs):
        p_fwd = canopy_ring_pt(-1.68, 1.44, 0.72, 0.04, ang)
        p_mid = canopy_ring_pt(-0.34, 1.50, 0.82, 0.02, ang)
        p_aft = canopy_ring_pt(0.76, 1.56, 0.88, 0.00, ang)
        add_cyl_e(hull_objs, f"CanopyStrutFwd_{idx}", p_mid, p_fwd, rad * 1.12, rad * 0.86, segs=10, mat=pal["strut"])
        add_cyl_e(hull_objs, f"CanopyStrutAft_{idx}", p_aft, p_mid, rad * 1.24, rad * 1.12, segs=10, mat=pal["strut"])
        # Machined aluminum rivet/clamp collars along each major canopy strut
        for t in (0.25, 0.58, 0.86):
            q0 = Vector(p_mid).lerp(Vector(p_fwd), t - 0.025)
            q1 = Vector(p_mid).lerp(Vector(p_fwd), t + 0.025)
            add_cyl_e(hull_objs, f"StrutClamp_{idx}_{int(t*100)}", q0, q1, rad * 1.18, rad * 1.18, segs=10, mat=pal["chrome"])
        if has_conduit:
            # Braided rubber hydraulic cable snaking neatly along the outer cheek of A-pillars
            sign = 1.0 if ang < 90.0 else -1.0
            pts_c = [
                e2b(p_mid[0] - sign * 0.022, p_mid[1] - 0.035, p_mid[2]),
                e2b((p_mid[0] + p_fwd[0]) * 0.5 - sign * 0.018, (p_mid[1] + p_fwd[1]) * 0.5 - 0.028, (p_mid[2] + p_fwd[2]) * 0.5),
                e2b(p_fwd[0] - sign * 0.015, p_fwd[1] - 0.022, p_fwd[2]),
            ]
            hull_objs.append(make_obj(f"StrutConduit_{idx}", bm_tube_path(pts_c, 0.011, 8), pal["rubber"]))

    # Iconic Falcon-style forward circular glazing brow bar (upper transverse mullion)
    for i in range(12):
        a0 = 26.0 + (128.0 * i / 12)
        a1 = 26.0 + (128.0 * (i + 1) / 12)
        p0 = canopy_ring_pt(-1.38, 1.46, 0.74, 0.04, a0)
        p1 = canopy_ring_pt(-1.38, 1.46, 0.74, 0.04, a1)
        add_cyl_e(hull_objs, f"TransomBar_{i}", p0, p1, 0.016, 0.016, segs=8, mat=pal["strut"])

    # Sidewall lower interior hull panels (port & starboard tucked cleanly BELOW window sills!) + cabin floor + aft bulkhead wall
    add_box_e(hull_objs, "CabinFloor", (CX, -0.94, -0.35), (1.58, 0.05, 1.32), (0, 0, 0), pal["dash"], bevel_w=0.008)
    # Treadplate floor strips
    for fx in (-1.30, -0.90, -0.55, -0.18, 0.22):
        add_box_e(hull_objs, f"FloorRib_{fx:.2f}", (fx, -0.885, -0.25), (0.045, 0.009, 1.15), (0, 0, 0), pal["strut"], bevel_w=0.003)

    # Low sleek curved starboard sill wall & padded leather elbow bolster (NEVER blocks right canopy window!)
    add_box_e(hull_objs, "StbdWall", (0.86, -0.62, -0.25), (0.07, 0.28, 1.18), (0, 0, -0.16), pal["dash"], bevel_w=0.012)
    add_box_e(hull_objs, "StbdSillCap", (0.81, -0.34, -0.30), (0.06, 0.022, 1.14), (0, 0, -0.06), pal["strut"], bevel_w=0.007)
    add_box_e(hull_objs, "StbdCrimsonTrim", (0.77, -0.38, -0.34), (0.018, 0.028, 1.04), (0, 0, -0.14), pal["crimson"], bevel_w=0.004)
    add_box_e(hull_objs, "StbdArmBolster", (0.71, -0.48, -0.14), (0.070, 0.040, 0.52), (0, 0, 0.0), pal["leather"], bevel_w=0.014)

    # Low sleek curved port sill wall & padded leather elbow bolster beside left co-pilot seat!
    add_box_e(hull_objs, "PortWall", (-1.96, -0.62, -0.25), (0.07, 0.28, 1.18), (0, 0, 0.16), pal["dash"], bevel_w=0.012)
    add_box_e(hull_objs, "PortSillCap", (-1.91, -0.34, -0.30), (0.06, 0.022, 1.14), (0, 0, 0.06), pal["strut"], bevel_w=0.007)
    add_box_e(hull_objs, "PortCrimsonTrim", (-1.87, -0.38, -0.34), (0.018, 0.028, 1.04), (0, 0, 0.14), pal["crimson"], bevel_w=0.004)
    add_box_e(hull_objs, "PortArmBolster", (-1.81, -0.48, -0.14), (0.070, 0.040, 0.52), (0, 0, 0.0), pal["leather"], bevel_w=0.014)

    # Aft cockpit padded bulkhead & circular Corellian corridor doorway frame behind the two seats
    add_box_e(hull_objs, "AftWallPort", (-1.38, -0.08, 0.80), (0.58, 0.86, 0.06), (0, 0, 0), pal["bulkhead"], bevel_w=0.012)
    add_box_e(hull_objs, "AftWallStbd", (0.28, -0.08, 0.80), (0.58, 0.86, 0.06), (0, 0, 0), pal["bulkhead"], bevel_w=0.012)
    add_box_e(hull_objs, "AftWallTop", (CX, 0.60, 0.80), (0.42, 0.24, 0.06), (0, 0, 0), pal["pad_dark"], bevel_w=0.012)
    # Padded ribbed acoustic bulkhead cushions behind the port co-pilot seat (authentic Ebon Hawk / Falcon vibe!)
    for i in range(4):
        add_box_e(hull_objs, f"AftPad_{i}", (-1.35, -0.32 + i * 0.22, 0.73), (0.44, 0.085, 0.032), (0, 0, 0), pal["pad_dark"], bevel_w=0.012)

    # --------------------------------------------------------------------------------------------
    # B. WIDE OVERHEAD CORELLIAN SWITCH DECK (FLUSH INTEGRATED WITH CANOPY ARCH — ZERO FLOATING BAR!)
    # --------------------------------------------------------------------------------------------
    add_box_e(hull_objs, "OverheadDeck", (CX, 0.74, -0.82), (1.06, 0.045, 0.34), (0.18, 0, 0), pal["dash"], bevel_w=0.010)
    # Integrated beveled nose fairing sealing overhead deck cleanly to upper arch
    add_box_e(hull_objs, "OverheadFairing", (CX, 0.76, -1.10), (1.02, 0.026, 0.06), (0.24, 0, 0), pal["strut"], bevel_w=0.006)
    # Overhead ceiling acoustic ribs spanning back behind overhead deck
    for rz in (-0.30, 0.05, 0.40):
        add_box_e(hull_objs, f"CeilRib_{rz:.2f}", (CX, 0.81, rz), (1.10, 0.036, 0.065), (0, 0, 0), pal["pad_dark"], bevel_w=0.012)

    # Overhead backlit indicator strips & machined chrome toggle switches + safety cages!
    sw_colors = [em_amber, em_cyan, em_ivory, em_green, em_cyan, em_amber, em_ivory, em_red, em_cyan, em_green]
    for si in range(10):
        sx = CX - 0.82 + si * 0.182
        add_box_e(hull_objs, f"OhBezel_{si}", (sx, 0.688, -0.96), (0.024, 0.012, 0.018), (0.18, 0, 0), pal["chrome"], bevel_w=0.002)
        em_bm = bm_box(e2b(sx, 0.677, -0.96), (0.016, 0.011, 0.005), (0.18, 0, 0))
        extra_objs.append(make_obj(f"OhLamp_{si}", em_bm, sw_colors[si % len(sw_colors)], smooth=False))
        add_cyl_e(hull_objs, f"OhToggle_{si}", (sx, 0.708, -0.78), (sx, 0.664, -0.76), 0.005, 0.0035, segs=8, mat=pal["chrome"])
        add_box_e(hull_objs, f"OhGuard_{si}", (sx + 0.022, 0.686, -0.78), (0.004, 0.020, 0.022), (0.18, 0, 0), pal["strut"], bevel_w=0.001)

    # --------------------------------------------------------------------------------------------
    # C. RENDERED LEFT CO-PILOT SEAT (`x = -1.10`) — ONLY LEFT SEAT RENDERED (LOOK LEFT TO SEE IT!)
    # --------------------------------------------------------------------------------------------
    SX = -1.10
    SZ = 0.04
    # Heavy hydraulic swivel pedestal & deck mounting plate
    add_cyl_e(hull_objs, "CoSeatPedestal", (SX, -0.92, SZ + 0.04), (SX, -0.60, SZ + 0.04), 0.11, 0.085, segs=18, mat=pal["strut"])
    add_cyl_e(hull_objs, "CoSeatBaseFlange", (SX, -0.92, SZ + 0.04), (SX, -0.87, SZ + 0.04), 0.22, 0.18, segs=18, mat=pal["chrome"])
    # Contoured steel bucket seat shell under cushions
    add_box_e(hull_objs, "CoSeatPanShell", (SX, -0.58, SZ - 0.02), (0.26, 0.040, 0.25), (0.08, 0, 0), pal["strut"], bevel_w=0.012)
    add_box_e(hull_objs, "CoSeatBackShell", (SX, -0.22, SZ + 0.27), (0.25, 0.34, 0.042), (-0.18, 0, 0), pal["strut"], bevel_w=0.014)

    # Stitched weathered Corellian saddle-leather ribbed seat pan cushions (5 bolster pads!)
    for bi in range(4):
        bz = SZ - 0.20 + bi * 0.105
        add_box_e(hull_objs, f"CoPanCush_{bi}", (SX, -0.535 + bi * 0.007, bz), (0.20, 0.036, 0.046), (0.08, 0, 0), pal["leather"], bevel_w=0.014)
    # Raised lateral thigh bolsters
    for sgn in (-1.0, 1.0):
        add_box_e(hull_objs, f"CoThighBol_{sgn:+.0f}", (SX + sgn * 0.225, -0.50, SZ - 0.02), (0.055, 0.060, 0.23), (0.08, 0, -sgn * 0.20), pal["leather"], bevel_w=0.016)

    # Contoured horizontal ribbed leather backrest cushions (5 lush stitched ribs!)
    for bi in range(5):
        by = -0.42 + bi * 0.102
        bz = SZ + 0.195 + bi * 0.018
        add_box_e(hull_objs, f"CoBackCush_{bi}", (SX, by, bz), (0.195, 0.044, 0.045), (-0.18, 0, 0), pal["leather"], bevel_w=0.015)
    # Side torso wrap bolsters on backrest
    for sgn in (-1.0, 1.0):
        add_box_e(hull_objs, f"CoSideWrap_{sgn:+.0f}", (SX + sgn * 0.225, -0.22, SZ + 0.21), (0.052, 0.28, 0.075), (-0.18, sgn * 0.26, 0), pal["leather"], bevel_w=0.016)

    # Twin machined steel headrest posts + iconic Corellian winged padded headrest!
    for sgn in (-1.0, 1.0):
        add_cyl_e(hull_objs, f"CoHeadPost_{sgn:+.0f}", (SX + sgn * 0.085, 0.04, SZ + 0.28), (SX + sgn * 0.085, 0.15, SZ + 0.29), 0.014, 0.014, segs=10, mat=pal["chrome"])
    add_box_e(hull_objs, "CoHeadrestCore", (SX, 0.20, SZ + 0.265), (0.145, 0.085, 0.058), (-0.08, 0, 0), pal["pad_dark"], bevel_w=0.020)
    for sgn in (-1.0, 1.0):
        add_box_e(hull_objs, f"CoHeadWing_{sgn:+.0f}", (SX + sgn * 0.16, 0.20, SZ + 0.235), (0.042, 0.078, 0.056), (-0.08, sgn * 0.42, 0), pal["leather"], bevel_w=0.015)

    # Folding padded co-pilot armrests + silver hinge brackets + harness straps!
    for sgn in (-1.0, 1.0):
        add_box_e(hull_objs, f"CoArmRest_{sgn:+.0f}", (SX + sgn * 0.285, -0.34, SZ - 0.02), (0.044, 0.036, 0.22), (0.0, 0, 0), pal["leather"], bevel_w=0.012)
        add_cyl_e(hull_objs, f"CoArmPivot_{sgn:+.0f}", (SX + sgn * 0.24, -0.34, SZ + 0.18), (SX + sgn * 0.30, -0.34, SZ + 0.18), 0.022, 0.022, segs=10, mat=pal["chrome"])
        # Shoulder harness webbing draped neatly over backrest
        add_box_e(hull_objs, f"CoHarness_{sgn:+.0f}", (SX + sgn * 0.115, -0.14, SZ + 0.175), (0.024, 0.22, 0.008), (-0.18, 0, sgn * 0.06), pal["rubber"], bevel_w=0.002)
        add_box_e(hull_objs, f"CoBuckle_{sgn:+.0f}", (SX + sgn * 0.115, -0.26, SZ + 0.155), (0.028, 0.024, 0.010), (-0.18, 0, 0), pal["chrome"], bevel_w=0.002)

    # Note: Starboard pilot seat (x=0.00) intentionally omits backrest/headrest so camera NEVER clips!
    # Only a low hidden thigh bolster far below view (`y=-0.72`) grounds the starboard seating bay.
    add_box_e(hull_objs, "PilotLowBase", (0.0, -0.78, 0.06), (0.24, 0.05, 0.22), (0, 0, 0), pal["pad_dark"], bevel_w=0.012)

    # --------------------------------------------------------------------------------------------
    # D. SILKY-SMOOTH CONTINUOUS LOFTED CORELLIAN GLARE-SHIELD & RECESSED INSTRUMENT BAY
    #    (Single smooth curved sweep — ZERO stepped boxes, and recessed cleanly BELOW all monitors!)
    # --------------------------------------------------------------------------------------------
    glare_rings = []
    trim_rings = []
    bay_rings = []
    n_curve = 28
    for i in range(n_curve + 1):
        t = i / n_curve
        x = -1.92 + t * 2.74
        d = (x - CX) / 1.38
        # Smooth sweeping bow arc matching the conical canopy glass!
        z_front = -1.52 + d * d * 0.30
        z_lip = -1.16 + d * d * 0.24
        z_knee = -0.86 + d * d * 0.16
        # Cross-section of padded Corellian anti-glare eyebrow hood (runs cleanly at y=-0.35..-0.29!)
        glare_rings.append([
            e2b(x, -0.355, z_front),
            e2b(x, -0.310, z_front + 0.08),
            e2b(x, -0.295, z_lip),
            e2b(x, -0.335, z_lip + 0.02),
            e2b(x, -0.385, z_front + 0.04),
        ])
        # Signature crimson Corellian pinstripe inlaid cleanly along the glare-shield brow!
        trim_rings.append([
            e2b(x, -0.294, z_lip - 0.015),
            e2b(x, -0.289, z_lip + 0.008),
            e2b(x, -0.304, z_lip + 0.014),
            e2b(x, -0.308, z_lip - 0.015),
        ])
        # Deeply recessed lower instrument shelf & knee bolster (sits CLEANLY under CRT, Radar Dish & System Map!)
        bay_rings.append([
            e2b(x, -0.365, z_lip - 0.06),   # Upper recessed shelf behind monitors
            e2b(x, -0.455, z_lip + 0.12),   # Angled lower instrument desk
            e2b(x, -0.505, z_knee),         # Front bevel edge toward pilot knees
            e2b(x, -0.720, z_knee - 0.04),  # Deep lower footwell skirt
            e2b(x, -0.720, z_front + 0.04),
            e2b(x, -0.385, z_front + 0.04),
        ])
    hull_objs.append(make_obj("GlareShieldSmooth", bm_loft_rings(glare_rings, True, True), pal["pad_dark"], smooth=True))
    hull_objs.append(make_obj("GlareCrimsonSmooth", bm_loft_rings(trim_rings, True, True), pal["crimson"], smooth=True))
    hull_objs.append(make_obj("InstrumentBaySmooth", bm_loft_rings(bay_rings, True, True), pal["dash"], smooth=True))

    # --------------------------------------------------------------------------------------------
    # E. SHARED CENTER CONSOLE PEDESTAL (`x = -0.55`, THROTTLE TRACK + HYPERDRIVE LEVER SLOT!)
    # --------------------------------------------------------------------------------------------
    add_box_e(hull_objs, "CenterPedestal", (CX, -0.66, -0.62), (0.24, 0.22, 0.48), (-0.14, 0, 0), pal["dash"], bevel_w=0.012)
    add_box_e(hull_objs, "CenterPedRailR", (CX + 0.23, -0.48, -0.62), (0.020, 0.032, 0.46), (-0.14, 0, 0), pal["strut"], bevel_w=0.005)
    add_box_e(hull_objs, "CenterPedRailL", (CX - 0.23, -0.48, -0.62), (0.020, 0.032, 0.46), (-0.14, 0, 0), pal["strut"], bevel_w=0.005)
    # Machined recessed throttle track plate on starboard side of center pedestal (x = -0.42, right under pilot's left hand!)
    add_box_e(hull_objs, "ThrottlePlate", (-0.42, -0.445, -0.66), (0.075, 0.016, 0.22), (-0.14, 0, 0), pal["chrome"], bevel_w=0.004)
    add_box_e(hull_objs, "ThrottleSlot", (-0.42, -0.436, -0.66), (0.016, 0.010, 0.175), (-0.14, 0, 0), pal["rubber"], bevel_w=0.002)
    # Recessed twin Millennium Falcon hyperdrive track plate (x = -0.64)
    add_box_e(hull_objs, "HyperPlate", (-0.64, -0.445, -0.68), (0.072, 0.016, 0.18), (-0.14, 0, 0), pal["strut"], bevel_w=0.004)
    for hx in (-0.665, -0.615):
        add_box_e(hull_objs, f"HyperSlot_{hx:.3f}", (hx, -0.436, -0.68), (0.009, 0.010, 0.145), (-0.14, 0, 0), pal["rubber"], bevel_w=0.001)
    # Center-console backlit tactile keypad rows aft of throttle
    for r in range(3):
        for c in range(4):
            kx = CX - 0.12 + c * 0.08
            kz = -0.34 - r * 0.065
            add_box_e(hull_objs, f"PedKey_{r}_{c}", (kx, -0.485 + r * 0.009, kz), (0.024, 0.009, 0.018), (-0.14, 0, 0), pal["chrome"], bevel_w=0.002)
            ec = [em_cyan, em_amber, em_ivory, em_green][(r * 4 + c) % 4]
            em_bm = bm_box(e2b(kx, -0.475 + r * 0.009, kz), (0.016, 0.012, 0.004), (-0.14, 0, 0))
            extra_objs.append(make_obj(f"PedKeyEm_{r}_{c}", em_bm, ec, smooth=False))

    # --------------------------------------------------------------------------------------------
    # F. PILOT STARBOARD INSTRUMENTS — ALL SITTING PROUD, BEVELED, AND 100% UNOCCLUDED ON THE RECESSED BAY!
    #    1. LEFT-OF-PILOT: RECESSED OT TARGETING COMPUTER CRT (`x = -0.36, y = -0.36, z = -0.97`)
    #    2. CENTER-OF-PILOT: STAR WARS 3D X-Y-Z RADAR EMITTER WELL (`x = 0.00, y = -0.38, z = -0.91`)
    #    3. RIGHT-OF-PILOT: 3D PLANET + MOON(S) SYSTEM MAP PROJECTOR (`x = +0.43, y = -0.37, z = -0.83`)
    # --------------------------------------------------------------------------------------------
    # 1. Recessed OT X-Wing / Falcon Targeting Computer CRT Hood + 3 Machined Brass/Chrome Knobs!
    crt_rot = (-0.32, 0.22, 0.0)
    add_box_e(hull_objs, "CrtChassis", (-0.37, -0.375, -1.005), (0.142, 0.102, 0.048), crt_rot, pal["strut"], bevel_w=0.007)
    add_box_e(hull_objs, "CrtWell", (-0.36, -0.368, -0.968), (0.122, 0.084, 0.010), crt_rot, pal["crt_well"], bevel_w=0.002)
    # Protective beveled top & side CRT sun-visor hood
    add_box_e(hull_objs, "CrtHoodTop", (-0.352, -0.278, -0.955), (0.142, 0.012, 0.056), (0.06, 0.22, 0), pal["strut"], bevel_w=0.004)
    for sgn in (-1.0, 1.0):
        add_box_e(hull_objs, f"CrtHoodSide_{sgn:+.0f}", (-0.36 + sgn * 0.132, -0.360, -0.955), (0.012, 0.090, 0.048), crt_rot, pal["strut"], bevel_w=0.004)
    # 3 knurled brass/chrome calibration dials beneath CRT
    for di, dx in enumerate((-0.072, 0.0, 0.072)):
        p0 = (-0.35 + dx, -0.455, -0.930)
        p1 = (-0.345 + dx, -0.448, -0.900)
        add_cyl_e(hull_objs, f"CrtKnob_{di}", p0, p1, 0.014, 0.012, segs=14, mat=pal["brass" if di == 1 else "chrome"])

    # 2. Central Star Wars x Elite: Dangerous 3D X-Y-Z Sensor Disc Emitter Dish (`x = 0.00, y = -0.385, z = -0.91`)!
    add_cyl_e(hull_objs, "RadarPedBase", (0.00, -0.465, -0.92), (0.00, -0.398, -0.91), 0.156, 0.142, segs=32, mat=pal["strut"])
    add_cyl_e(hull_objs, "RadarBrassRing", (0.00, -0.400, -0.91), (0.00, -0.378, -0.905), 0.146, 0.136, segs=32, mat=pal["brass"])
    add_cyl_e(hull_objs, "RadarEmitterLens", (0.00, -0.386, -0.908), (0.00, -0.374, -0.904), 0.118, 0.112, segs=28, mat=pal["crt_well"])
    for fi in range(8):
        fa = 2.0 * math.pi * fi / 8.0 + math.pi / 8.0
        fx = math.cos(fa) * 0.140
        fz = -0.908 + math.sin(fa) * 0.140
        add_box_e(hull_objs, f"RadarFin_{fi}", (fx, -0.380, fz), (0.012, 0.015, 0.022), (0.0, -fa, 0.0), pal["chrome"], bevel_w=0.002)

    # 3. Starboard 3D Planet & Moon(s) System Map Astrogation Holo-Emitter (`x = +0.43, y = -0.375, z = -0.83`)!
    sys_x, sys_z = 0.43, -0.83
    add_cyl_e(hull_objs, "SysMapPedBase", (sys_x, -0.475, sys_z - 0.02), (sys_x, -0.392, sys_z), 0.138, 0.122, segs=28, mat=pal["strut"])
    add_cyl_e(hull_objs, "SysMapBrassCollar", (sys_x, -0.395, sys_z), (sys_x, -0.372, sys_z + 0.004), 0.126, 0.114, segs=28, mat=pal["brass"])
    add_cyl_e(hull_objs, "SysMapLensCore", (sys_x, -0.376, sys_z + 0.002), (sys_x, -0.364, sys_z + 0.005), 0.092, 0.086, segs=24, mat=pal["crt_well"])
    for ci in range(4):
        ca = math.radians(45.0 + ci * 90.0)
        p0 = (sys_x + math.cos(ca) * 0.118, -0.378, sys_z + math.sin(ca) * 0.118)
        p1 = (sys_x + math.cos(ca) * 0.100, -0.336, sys_z + math.sin(ca) * 0.100)
        add_cyl_e(hull_objs, f"SysClaw_{ci}", p0, p1, 0.011, 0.006, segs=10, mat=pal["brass"])

    # 4. Starboard Sidewall Systems Switch Bank & Vitals Strip Console (`x = +0.62, y = -0.39, z = -0.58`)
    add_box_e(hull_objs, "StbdSidePanel", (0.63, -0.42, -0.52), (0.095, 0.040, 0.24), (-0.12, -0.18, 0.56), pal["dash"], bevel_w=0.006)
    for si in range(6):
        sz = -0.66 + si * 0.056
        add_cyl_e(hull_objs, f"StbdSw_{si}", (0.62, -0.40, sz), (0.585, -0.375, sz), 0.005, 0.0035, segs=8, mat=pal["chrome"])
        ec = [em_cyan, em_cyan, em_green, em_amber, em_amber, em_red][si]
        em_bm = bm_box(e2b(0.585, -0.408, sz), (0.008, 0.012, 0.006), (0, 0, 0.56))
        extra_objs.append(make_obj(f"StbdSwEm_{si}", em_bm, ec, smooth=False))

    # 5. Steering Column Recess Housing for Pilot's Animated Yoke (`x = 0.00, y = -0.54, z = -0.84`)
    add_cyl_e(hull_objs, "YokeBoot", (0.00, -0.55, -0.96), (0.00, -0.525, -0.78), 0.072, 0.058, segs=16, mat=pal["rubber"])
    add_cyl_e(hull_objs, "YokeCollar", (0.00, -0.53, -0.80), (0.00, -0.522, -0.76), 0.064, 0.062, segs=16, mat=pal["chrome"])

    # --------------------------------------------------------------------------------------------
    # G. PORT CO-PILOT CONSOLE (`x = -1.10`) — RICHLY DETAILED WHEN YOU LOOK LEFT!
    # --------------------------------------------------------------------------------------------
    # Co-pilot static dual-grip yoke (visible beside the left seat!)
    add_cyl_e(hull_objs, "CoYokeShaft", (SX, -0.54, -0.96), (SX, -0.48, -0.68), 0.034, 0.026, segs=12, mat=pal["strut"])
    add_box_e(hull_objs, "CoYokeBar", (SX, -0.46, -0.65), (0.14, 0.018, 0.020), (0, 0, 0), pal["strut"], bevel_w=0.005)
    for sgn in (-1.0, 1.0):
        add_cyl_e(hull_objs, f"CoYokeGrip_{sgn:+.0f}", (SX + sgn * 0.135, -0.49, -0.64), (SX + sgn * 0.145, -0.37, -0.64), 0.018, 0.016, segs=12, mat=pal["rubber"])
    add_cyl_e(hull_objs, "CoYokeHub", (SX, -0.455, -0.66), (SX, -0.455, -0.625), 0.032, 0.028, segs=14, mat=pal["crimson"])

    # Co-pilot recessed diagnostic MFD screens & illuminated Star Wars status lamps!
    for mi, mx in enumerate((-1.36, -0.92)):
        add_box_e(hull_objs, f"CoMfdFrame_{mi}", (mx, -0.38, -1.04), (0.17, 0.10, 0.032), (-0.36, -0.14, 0), pal["strut"], bevel_w=0.006)
        add_box_e(hull_objs, f"CoMfdWell_{mi}", (mx, -0.375, -1.015), (0.145, 0.082, 0.008), (-0.36, -0.14, 0), pal["crt_well"], bevel_w=0.002)
        # Crisp glowing diagnostic bars on co-pilot screen (pure sci-fi mood when glancing left!)
        for bi in range(4):
            em_c = [em_cyan, em_amber, em_green, em_cyan][(mi + bi) % 4]
            bw = 0.095 - bi * 0.014
            em_bm = bm_box(e2b(mx - 0.02, -0.335 - bi * 0.026, -1.002 + bi * 0.011), (bw, 0.004, 0.007), (-0.36, -0.14, 0))
            extra_objs.append(make_obj(f"CoMfdBar_{mi}_{bi}", em_bm, em_c, smooth=False))
    # Port sidewall circuit breaker & switch panel beside co-pilot's left arm
    add_box_e(hull_objs, "PortSidePanel", (-1.72, -0.42, -0.52), (0.095, 0.040, 0.24), (-0.12, 0.18, -0.56), pal["dash"], bevel_w=0.006)
    for si in range(6):
        sz = -0.66 + si * 0.056
        ec = [em_amber, em_cyan, em_cyan, em_green, em_ivory, em_amber][si]
        em_bm = bm_box(e2b(-1.67, -0.408, sz), (0.008, 0.012, 0.006), (0, 0, -0.56))
        extra_objs.append(make_obj(f"PortSwEm_{si}", em_bm, ec, smooth=False))

    # --------------------------------------------------------------------------------------------
    # H. EXTERIOR ASYMMETRIC EBON HAWK FORWARD BOW MANDIBLES & WINGTIP HEAVY LASER CANNONS
    #    (Centered on flight-deck centerline `CX = -0.55` for authentic 2-seat YT-1300 / Dynamic-class look!)
    # --------------------------------------------------------------------------------------------
    for sgn, tag in ((-1.0, "Port"), (1.0, "Stbd")):
        # Main tapered armored Corellian forward mandible hull!
        r_root = [
            e2b(CX + sgn * 0.42, -0.54, -1.78),
            e2b(CX + sgn * 1.48, -0.58, -1.78),
            e2b(CX + sgn * 1.54, -0.96, -1.78),
            e2b(CX + sgn * 0.40, -0.96, -1.78),
        ]
        r_mid = [
            e2b(CX + sgn * 0.36, -0.58, -4.30),
            e2b(CX + sgn * 1.18, -0.62, -4.30),
            e2b(CX + sgn * 1.24, -0.92, -4.30),
            e2b(CX + sgn * 0.34, -0.92, -4.30),
        ]
        r_tip = [
            e2b(CX + sgn * 0.30, -0.62, -6.55),
            e2b(CX + sgn * 0.78, -0.65, -6.55),
            e2b(CX + sgn * 0.82, -0.84, -6.55),
            e2b(CX + sgn * 0.28, -0.84, -6.55),
        ]
        if sgn < 0.0:
            r_root, r_mid, r_tip = list(reversed(r_root)), list(reversed(r_mid)), list(reversed(r_tip))
        hull_objs.append(make_obj(f"ExtMandible_{tag}", bm_loft_rings([r_root, r_mid, r_tip], True, True), pal["ext_hull"], bevel_w=0.025))
        # Ebon Hawk signature crimson forward armor accent plates on top of each mandible!
        add_box_e(hull_objs, f"ExtRedStripe_{tag}", (CX + sgn * 0.86, -0.565, -3.55), (0.28, 0.024, 1.38), (0.015, -sgn * 0.08, 0), pal["crimson"], bevel_w=0.008)
        # Forward dorsal cooling vents & sensor greebles
        for gi in range(3):
            add_box_e(hull_objs, f"ExtVent_{tag}_{gi}", (CX + sgn * 0.68, -0.575, -2.55 - gi * 0.42), (0.16, 0.022, 0.10), (0, 0, 0), pal["strut"], bevel_w=0.004)
        # Mandible tip heavy laser cannon housing & twin barrel shroud
        add_cyl_e(hull_objs, f"ExtCannonBase_{tag}", (CX + sgn * 0.96, -0.66, -3.10), (CX + sgn * 0.82, -0.66, -5.65), 0.095, 0.068, segs=14, mat=pal["strut"])
        add_cyl_e(hull_objs, f"ExtCannonBarrel_{tag}", (CX + sgn * 0.82, -0.66, -5.55), (CX + sgn * 0.76, -0.66, -6.85), 0.042, 0.028, segs=12, mat=pal["chrome"])
        # Wide outboard Corellian saucer hull wing shoulders visible through far side windows
        add_box_e(hull_objs, f"ExtSaucerWing_{tag}", (CX + sgn * 2.55, -0.78, -2.40), (1.35, 0.16, 1.65), (0.0, sgn * 0.24, -sgn * 0.05), pal["ext_hull"], bevel_w=0.030)
        add_box_e(hull_objs, f"ExtWingRed_{tag}", (CX + sgn * 2.35, -0.61, -2.55), (0.58, 0.022, 0.95), (0.0, sgn * 0.24, -sgn * 0.05), pal["crimson"], bevel_w=0.008)
        # Subtle port red / starboard green navigation beacon tips
        nav_em = em_red if sgn < 0.0 else em_green
        nav_bm = bm_ellipsoid(e2b(CX + sgn * 0.80, -0.62, -6.45), (0.032, 0.032, 0.024), 12, 8)
        extra_objs.append(make_obj(f"ExtNav_{tag}", nav_bm, nav_em, smooth=True))

    bake_and_export_glb("ebon_hawk_cockpit", hull_objs, extra_objs, out_path, res=res)


# ================================================================================================
# 3. ASSET 2: CORELLIAN V-SWEPT DUAL-GRIP FLIGHT YOKE (`ebon_hawk_yoke.glb`)
# ================================================================================================

def build_ebon_hawk_yoke(out_path, res=1024):
    """Yoke origin `(0, 0, 0)` is the steering pivot; handles sit cleanly at Engine `(±0.145, +0.115, +0.055)`."""
    reset_scene()
    pal = make_cockpit_palette()
    hull_objs = []
    extra_objs = []
    em_red = make_emissive_material("Yoke_FireRed", (1.0, 0.20, 0.14), 2.2)
    em_amber = make_emissive_material("Yoke_MslAmber", (1.0, 0.68, 0.16), 2.2)
    em_cyan = make_emissive_material("Yoke_BoostCyan", (0.20, 0.90, 1.0), 2.0)

    # Machined titanium steering shaft entering column boot
    add_cyl_e(hull_objs, "YokeShaft", (0.0, 0.0, -0.18), (0.0, 0.032, 0.056), 0.026, 0.024, segs=18, mat=pal["chrome"])
    # Sculpted Corellian center yoke hub housing + crimson-brass Ebon Hawk horn medallion
    add_cyl_e(hull_objs, "YokeHubBack", (0.0, 0.036, 0.025), (0.0, 0.036, 0.072), 0.046, 0.042, segs=22, mat=pal["strut"])
    add_cyl_e(hull_objs, "YokeHubCrimson", (0.0, 0.036, 0.068), (0.0, 0.036, 0.080), 0.036, 0.034, segs=22, mat=pal["crimson"])
    add_cyl_e(hull_objs, "YokeHubBrass", (0.0, 0.036, 0.078), (0.0, 0.036, 0.086), 0.022, 0.018, segs=18, mat=pal["brass"])
    # Subtle glowing boost bar on top of yoke hub
    em_bm = bm_box(e2b(0.0, 0.076, 0.068), (0.024, 0.005, 0.004))
    extra_objs.append(make_obj("YokeBoostLed", em_bm, em_cyan, smooth=False))

    # V-swept Corellian titanium yoke arms + ergonomic contoured leather-wrapped dual handles!
    for sgn, tag in ((-1.0, "L"), (1.0, "R")):
        add_box_e(hull_objs, f"YokeArm_{tag}", (sgn * 0.076, 0.054, 0.056), (0.074, 0.016, 0.018), (0, 0, sgn * 0.24), pal["strut"], bevel_w=0.005)
        add_box_e(hull_objs, f"YokeArmFlange_{tag}", (sgn * 0.076, 0.068, 0.060), (0.064, 0.005, 0.012), (0, 0, sgn * 0.24), pal["chrome"], bevel_w=0.002)
        # Contoured vertical-canted handgrip (centered at Engine (±0.145, +0.115, +0.055))
        g_bot = (sgn * 0.136, 0.050, 0.055)
        g_top = (sgn * 0.152, 0.178, 0.055)
        add_cyl_e(hull_objs, f"YokeGrip_{tag}", g_bot, g_top, 0.019, 0.0175, segs=18, mat=pal["rubber"])
        # Knurled aluminum guard rings top & bottom
        add_cyl_e(hull_objs, f"YokeColBot_{tag}", (sgn * 0.134, 0.038, 0.055), (sgn * 0.137, 0.058, 0.055), 0.023, 0.021, segs=16, mat=pal["chrome"])
        add_cyl_e(hull_objs, f"YokeColTop_{tag}", (sgn * 0.151, 0.172, 0.055), (sgn * 0.154, 0.190, 0.055), 0.021, 0.023, segs=16, mat=pal["chrome"])
        # Sculpted upper thumb button pod & crimson/amber trigger cap
        add_box_e(hull_objs, f"YokeThumbPod_{tag}", (sgn * 0.136, 0.184, 0.064), (0.016, 0.014, 0.014), (0, 0, -sgn * 0.15), pal["dash"], bevel_w=0.003)
        em_b = bm_ellipsoid(e2b(sgn * 0.132, 0.188, 0.076), (0.007, 0.005, 0.007), 10, 8)
        extra_objs.append(make_obj(f"YokeTrig_{tag}", em_b, em_red if sgn > 0 else em_amber, smooth=True))
        # Front index-finger blaster trigger lever
        add_box_e(hull_objs, f"YokeIdxTrig_{tag}", (sgn * 0.146, 0.142, 0.032), (0.007, 0.018, 0.010), (0.28, 0, 0), pal["brass"], bevel_w=0.002)

    bake_and_export_glb("ebon_hawk_yoke", hull_objs, extra_objs, out_path, res=res)


# ================================================================================================
# 4. ASSETS 3 & 4: SCULPTED ARTICULATED GLOVED PILOT HANDS & FOREARMS (`pilot_arm_r/l.glb`)
# ================================================================================================

def build_pilot_arm(side, out_path, res=1024):
    """
    Sculpts a realistic dark-leather Corellian flight-gloved hand wrapped around a grip + jacket forearm!
    Origin `(0, 0, 0)` in Engine space = exact grip-center inside the curled palm so placing the arm at
    a yoke handle or throttle T-bar seats the curled fingers seamlessly around the physical bar!
    Forearm extends along Engine `+Z` (back toward elbow/shoulder) with natural ergonomic slight cant.
    `side`: +1.0 = Right arm, -1.0 = Left arm.
    """
    reset_scene()
    pal = make_cockpit_palette()
    hull_objs = []
    extra_objs = []
    s = float(side)  # +1 right, -1 left
    tag = "R" if s > 0 else "L"

    # 1. Contoured palm & padded knuckle-guard back of hand wrapping the grip at `(0, 0, 0)`!
    # Palm back sits slightly outboard (+s*0.022) and aft (+0.020 Z) of the grip bar
    palm_c = (s * 0.022, -0.002, 0.026)
    add_box_e(hull_objs, f"PalmCore_{tag}", palm_c, (0.018, 0.044, 0.034), (0.08, -s * 0.18, s * 0.08), pal["glove"], bevel_w=0.012)
    # Armored tactical stitched knuckle ridge across back of glove
    add_box_e(hull_objs, f"KnuckleGuard_{tag}", (s * 0.034, 0.004, 0.006), (0.008, 0.040, 0.014), (0.06, -s * 0.12, 0), pal["pad_dark"], bevel_w=0.005)
    # Four sculpted curled fingers wrapping cleanly forward (`-Z`) and inward (`-s*X`) around the `19mm` grip!
    finger_specs = [
        ("Idx",  0.030, 0.0102),
        ("Mid",  0.010, 0.0106),
        ("Rng", -0.010, 0.0098),
        ("Pnk", -0.029, 0.0088),
    ]
    for fname, fy, fr in finger_specs:
        p0 = e2b(s * 0.026, fy, 0.012)        # Knuckle base
        p1 = e2b(s * 0.022, fy, -0.022)       # Proximal phalanx reaching forward
        p2 = e2b(-s * 0.010, fy, -0.028)      # Middle phalanx curving across front of grip
        p3 = e2b(-s * 0.022, fy, -0.004)      # Fingertip tucked firmly around inner side of grip
        hull_objs.append(make_obj(f"Finger_{tag}_{fname}", bm_tube_path([p0, p1, p2, p3], fr, 12), pal["glove"]))
        # Subtle knuckle pad cap
        kb = bm_ellipsoid(p0, (fr * 1.12, fr * 1.12, fr * 1.05), 10, 8)
        hull_objs.append(make_obj(f"Knuck_{tag}_{fname}", kb, pal["pad_dark"]))

    # Sculpted articulated thumb reaching up & inward onto the top fire-button pod!
    t0 = e2b(s * 0.012, 0.022, 0.032)
    t1 = e2b(-s * 0.008, 0.044, 0.022)
    t2 = e2b(-s * 0.018, 0.056, 0.008)
    hull_objs.append(make_obj(f"Thumb_{tag}", bm_tube_path([t0, t1, t2], 0.0115, 12), pal["glove"]))

    # 2. Wrist gauntlet cuff + strap buckle + ribbed Corellian pilot jacket forearm extending back (`+Z`)!
    add_cyl_e(hull_objs, f"GloveCuff_{tag}", (s * 0.022, -0.014, 0.052), (s * 0.036, -0.036, 0.145), 0.036, 0.043, segs=18, mat=pal["glove"])
    add_cyl_e(hull_objs, f"WristStrap_{tag}", (s * 0.025, -0.018, 0.072), (s * 0.028, -0.023, 0.094), 0.040, 0.041, segs=16, mat=pal["leather"])
    add_box_e(hull_objs, f"WristBuckle_{tag}", (s * 0.056, -0.012, 0.083), (0.008, 0.014, 0.014), (0, 0, 0), pal["chrome"], bevel_w=0.002)

    # Ribbed pilot jacket / Jedi flight-suit forearm running smoothly toward shoulder (`+Z = +0.13..+0.48`)
    arm_pts = [
        e2b(s * 0.034, -0.034, 0.135),
        e2b(s * 0.056, -0.068, 0.255),
        e2b(s * 0.082, -0.105, 0.385),
        e2b(s * 0.105, -0.135, 0.500),
    ]
    # Tapered elliptical forearm loft with subtle ribbed Corellian elbow padding!
    rings = []
    radii = [(0.046, 0.042), (0.054, 0.048), (0.060, 0.055), (0.064, 0.060)]
    for i, p in enumerate(arm_pts):
        if i == 0:
            t = (arm_pts[1] - p).normalized()
        elif i == len(arm_pts) - 1:
            t = (p - arm_pts[-2]).normalized()
        else:
            t = (arm_pts[i + 1] - arm_pts[i - 1]).normalized()
        u = t.cross(Vector((0, 0, 1))).normalized()
        v = t.cross(u).normalized()
        rx, rz = radii[i]
        ring = []
        for k in range(20):
            a = 2.0 * math.pi * k / 20.0
            ring.append(p + u * (math.cos(a) * rx) + v * (math.sin(a) * rz))
        rings.append(ring)
    hull_objs.append(make_obj(f"ForearmSleeve_{tag}", bm_loft_rings(rings, True, True), pal["sleeve"], smooth=True))

    # Brushed leather forearm vambrace / Corellian flight cuff straps (adds crisp silhouette detail!)
    for ri, rz_e in enumerate((0.175, 0.225, 0.275)):
        t_f = (rz_e - 0.135) / 0.365
        ax = s * (0.034 + t_f * 0.071)
        ay = -0.034 - t_f * 0.101
        add_cyl_e(
            hull_objs, f"VambraceRib_{tag}_{ri}",
            (ax, ay, rz_e - 0.012), (ax + s * 0.005, ay - 0.007, rz_e + 0.012),
            0.050 + ri * 0.003, 0.051 + ri * 0.003, segs=18, mat=pal["leather"],
        )

    bake_and_export_glb(f"pilot_arm_{tag.lower()}", hull_objs, extra_objs, out_path, res=res)


# ================================================================================================
# 5. CLI ENTRYPOINT
# ================================================================================================

def main():
    argv = sys.argv[sys.argv.index("--") + 1:] if "--" in sys.argv else []
    ap = argparse.ArgumentParser(description="Bake 2-seat Ebon Hawk cockpit & pilot control GLBs via Cycles GPU")
    ap.add_argument("--out", default=os.path.abspath(os.path.join(SCRIPT_DIR, "..", "..", "assets", "space_ships")))
    ap.add_argument("--res", type=int, default=2048, help="Cockpit texture resolution (default 2048)")
    ap.add_argument("--only", default="", help="Comma-separated subset: cockpit,yoke,arm_r,arm_l")
    args = ap.parse_args(argv)

    os.makedirs(args.out, exist_ok=True)
    only = {x.strip() for x in args.only.split(",") if x.strip()}
    t_all = time.time()

    if not only or "cockpit" in only:
        build_ebon_hawk_cockpit(os.path.join(args.out, "ebon_hawk_cockpit.glb"), res=args.res)
    if not only or "yoke" in only:
        build_ebon_hawk_yoke(os.path.join(args.out, "ebon_hawk_yoke.glb"), res=min(1024, args.res))
    if not only or "arm_r" in only:
        build_pilot_arm(+1.0, os.path.join(args.out, "pilot_arm_r.glb"), res=min(1024, args.res))
    if not only or "arm_l" in only:
        build_pilot_arm(-1.0, os.path.join(args.out, "pilot_arm_l.glb"), res=min(1024, args.res))

    print(f"[DONE] Baked Ebon Hawk cockpit suite into {args.out} in {time.time() - t_all:.1f}s")


if __name__ == "__main__":
    main()
