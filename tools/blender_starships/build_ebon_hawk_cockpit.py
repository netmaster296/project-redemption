"""
Project Redemption — Headless Blender 4.5 + AMD RX 7900 XTX HIP GPU Cycles-Baked
Photoreal Canonical 3951 BBY Dynamic-Class *Ebon Hawk* Left-Seat Cockpit Suite (`build_ebon_hawk_cockpit.py`)

Clean-room original 3951 BBY starship flight deck (LEGAL.md / PR-SCL v1.0) built to feature-film
photoreal PBR standards across 4 self-contained `.glb` assets in `assets/space_ships/`:

  1. `ebon_hawk_cockpit.glb` — True Dual-Seat Canonical *Ebon Hawk* Flight Deck (`CX = 0.00`):
       * **ATTON IN THE LEFT (`-X = -0.55`) PILOT SEAT** (`EYE_POS = (-0.55, 0.00, 0.00)`):
         - Pilot backrest/headrest intentionally omitted so first-person camera NEVER clips!
         - Integrated **Port Side Throttle Quadrant** (`x = -0.98, y = -0.445, z = -0.66`, pitch `-0.14`)
           right under Atton's palm-down left hand (`pilot_arm_l.glb`).
         - Left-of-pilot recessed OT Targeting Computer CRT (`x = -0.92, y = -0.366, z = -0.960`).
         - Center-of-pilot Corellian brass 3D X-Y-Z Radar Emitter Dish (`x = -0.55, y = -0.382, z = -0.908`).
         - Center-right Corellian brass 4-claw 3D Planet & Moon(s) System Map Emitter (`x = -0.11, y = -0.375, z = -0.835`).
         - Shared center console pedestal (`x = 0.00`) with twin chrome hyperdrive track slots,
           backlit keypad, braided power conduits, and scuffed center deck walkway!
       * **RICHLY DETAILED RIGHT (`+X = +0.55`) CO-PILOT STATION** (clearly visible in wide periphery & look-right):
         - Sculpted Corellian stitched weathered saddle-leather bucket seat (`x = +0.55, z = +0.04`),
           winged headrest on twin chrome posts, folding armrests, hydraulic swivel pedestal, and harness.
         - Sloped Co-Pilot Navicomputer & Deflector Shield console with recessed dark CRT wells,
           glowing cyan holographic nav-grid & deflector shield arcs, physical toggle switches,
           co-pilot dual-grip yoke, braided hoses, and starboard breaker bank.
       * **UNMISTAKABLE DYNAMIC-CLASS *EBON HAWK* ARCHITECTURE (`003ebo`):**
         - Heavy riveted chamfered dark-gunmetal multi-strut bow canopy with huge unobstructed forward
           viewports, enclosed curved ceiling lined with warm weathered Corellian cream-beige padded
           acoustic bulkheads, signature crimson-oxide interior trim stripes, aft octagonal *Ebon Hawk*
           corridor doorway frame, and overhead illuminated breaker/annunciator bank
           (`HYPERDRIVE / DEFLECTORS / ENGINES / WEAPONS`) with guarded chrome toggle switches!
         - Symmetric exterior weathered cream-grey & crimson Corellian forward bow mandibles & twin
           heavy laser cannons (`barrel tips = (±0.82, -0.66, -6.85)`).
       * **3 Dedicated 2048x2048 Cycles-Baked PBR Atlases** (`EbonHawk_FlightDeck`,
         `EbonHawk_CabinAndCoPilot`, `EbonHawk_ExteriorBow` — ~3.5K-4K effective interior texel density!).
  2. `ebon_hawk_yoke.glb` — 2048px Cycles-baked Corellian V-swept dual-grip flight yoke (origin `(0,0,0)`
       at steering pivot `(-0.55, -0.535, -0.70)`; handles at local `(±0.145, +0.115, +0.055)`).
  3. `pilot_arm_r.glb` — 2048px Cycles-baked Atton Rand right hand, oxblood fingerless suede gauntlet
       with brass wrist buckle, and organically pleated Corellian off-white linen sleeve (origin = grip center).
  4. `pilot_arm_l.glb` — 2048px Cycles-baked Atton Rand left hand, oxblood fingerless suede gauntlet,
       and pleated linen sleeve (smoothly shifts from port yoke grip to palm-down port throttle T-bar!).

Coordinate convention (100% aligned with `space_combat.rs` via glTF `export_yup=True`):
  Engine +X (Starboard / Right)  = Blender +X -> glTF +X
  Engine +Y (Up / Dorsal)        = Blender +Z -> glTF +Y
  Engine -Z (Forward / Nose)     = Blender +Y -> glTF -Z

Usage:
  "C:/Program Files/Blender Foundation/Blender 4.5/blender.exe" --background --python tools/blender_starships/build_ebon_hawk_cockpit.py -- --out assets/space_ships --res 2048 --renders <artifact_dir>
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
    bm_box,
    bm_cylinder_between,
    bm_ellipsoid,
    bm_loft_rings,
    make_emissive_material,
    make_obj,
    reset_scene,
    set_sharp_auto_smooth,
    srgb_to_lin,
)


# ================================================================================================
# 0. EXACT LEFT-SEAT EBON HAWK ANCHOR CONSTANTS (SHARED WITH `space_combat.rs`!)
# ================================================================================================

CX = 0.00           # Flight-deck & hull centerline (symmetric bow mandibles & canopy!)
PILOT_X = -0.55     # Atton Rand seated in the LEFT (`-X`) pilot seat!
COPILOT_X = 0.55    # Sculpted Corellian co-pilot seat & navicomputer on the RIGHT (`+X`)!

EYE_POS = (PILOT_X, 0.00, 0.00)
YOKE_PIVOT = (PILOT_X, -0.535, -0.70)
THROTTLE_BASE = (-0.98, -0.445, -0.66)   # Port side throttle quadrant under Atton's left hand!
HYPERDRIVE_BASE = (0.00, -0.440, -0.68)  # Twin chrome hyperdrive levers on center pedestal!
CRT_CENTER = (-0.92, -0.366, -0.960)
RADAR_EMITTER = (PILOT_X, -0.372, -0.904)
RADAR_CENTER = (PILOT_X, -0.296, -0.892)
SYSMAP_EMITTER = (-0.11, -0.364, -0.835)
SYSMAP_CENTER = (-0.11, -0.256, -0.830)
KLAXON_POS = (PILOT_X, 0.648, -0.96)
CANNON_TIP_L = (-0.82, -0.66, -6.85)
CANNON_TIP_R = ( 0.82, -0.66, -6.85)


# ================================================================================================
# 1. ENGINE Y-UP <-> BLENDER Z-UP HELPERS (UNAMBIGUOUS INTRINSIC ROTATION ORDER!)
# ================================================================================================

def e2b(x, y, z):
    """Converts Engine cockpit local `(ex, ey, ez)` -> Blender `(bx, by, bz) = (ex, -ez, ey)`."""
    return Vector((float(x), -float(z), float(y)))


def v_e2b(v):
    return Vector((v.x, -v.z, v.y))


def rot_e_mat3(rot_e):
    """Unambiguous Engine Y-up rotation: roll_z -> local pitch_x -> world yaw_y."""
    pitch, yaw, roll = rot_e
    return (
        Matrix.Rotation(yaw, 3, "Y")
        @ Matrix.Rotation(pitch, 3, "X")
        @ Matrix.Rotation(roll, 3, "Z")
    )


def rot_e_to_blender_mat4(rot_e):
    ex_m = rot_e_mat3(rot_e)
    bx_axis = v_e2b(ex_m @ Vector((1, 0, 0)))
    by_axis = v_e2b(ex_m @ Vector((0, 0, -1)))
    bz_axis = v_e2b(ex_m @ Vector((0, 1, 0)))
    return Matrix((
        (bx_axis.x, by_axis.x, bz_axis.x, 0.0),
        (bx_axis.y, by_axis.y, bz_axis.y, 0.0),
        (bx_axis.z, by_axis.z, bz_axis.z, 0.0),
        (0.0, 0.0, 0.0, 1.0),
    ))


def add_box_e(objs, name, center_e, half_size_e, rot_e=(0.0, 0.0, 0.0), mat=None, bevel_w=0.005, bevel_seg=2):
    bm = bmesh.new()
    bmesh.ops.create_cube(bm, size=2.0)
    rot_b = rot_e_to_blender_mat4(rot_e)
    scale_m = Matrix.Diagonal((half_size_e[0], half_size_e[2], half_size_e[1], 1.0))
    xf = Matrix.Translation(e2b(*center_e)) @ rot_b @ scale_m
    bmesh.ops.transform(bm, matrix=xf, verts=bm.verts)
    obj = make_obj(name, bm, mat, smooth=True, bevel_w=bevel_w, bevel_seg=bevel_seg)
    objs.append(obj)
    return obj


def add_cyl_e(objs, name, p0_e, p1_e, r0, r1=None, segs=16, mat=None, bevel_w=0.0):
    if r1 is None:
        r1 = r0
    bm = bm_cylinder_between(e2b(*p0_e), e2b(*p1_e), r0, r1, segs=segs, cap=True)
    obj = make_obj(name, bm, mat, smooth=True, bevel_w=bevel_w, bevel_seg=1)
    objs.append(obj)
    return obj


def add_beam_between_e(objs, name, p0_e, p1_e, half_w, half_h, mat, up_hint_e=(0.0, 1.0, 0.0), bevel_w=0.006):
    """Heavy beveled rectangular/chamfered structural box-beam connecting p0_e to p1_e (authentic Ebon Hawk struts!)."""
    p0, p1 = Vector(p0_e), Vector(p1_e)
    d = p1 - p0
    length = d.length
    if length < 1e-5:
        return None
    fwd = d / length
    uh = Vector(up_hint_e)
    side = fwd.cross(uh)
    if side.length_squared < 1e-5:
        side = fwd.cross(Vector((1.0, 0.0, 0.0)))
    side.normalize()
    up = side.cross(fwd).normalized()

    mid = (p0 + p1) * 0.5
    bx = v_e2b(side)
    by = v_e2b(fwd)
    bz = v_e2b(up)
    rot_b = Matrix((
        (bx.x, by.x, bz.x, 0.0),
        (bx.y, by.y, bz.y, 0.0),
        (bx.z, by.z, bz.z, 0.0),
        (0.0, 0.0, 0.0, 1.0),
    ))
    bm = bmesh.new()
    bmesh.ops.create_cube(bm, size=2.0)
    scale_m = Matrix.Diagonal((half_w, length * 0.5, half_h, 1.0))
    xf = Matrix.Translation(e2b(*mid)) @ rot_b @ scale_m
    bmesh.ops.transform(bm, matrix=xf, verts=bm.verts)
    obj = make_obj(name, bm, mat, smooth=True, bevel_w=bevel_w, bevel_seg=2)
    objs.append(obj)
    return obj


def add_swept_arch_e(objs, name, center_z, rx, ry, cy, hw, hh, a0_deg, a1_deg, segs, mat):
    """Smoothly lofted continuous chamfered-rectangular aerospace canopy arch (ZERO segmented miter seams!)."""
    ch = min(hw, hh) * 0.28
    # 8-point chamfered box cross-section in (radial_r, depth_z)
    prof = [
        (-hh + ch, -hw),
        ( hh - ch, -hw),
        ( hh,      -hw + ch),
        ( hh,       hw - ch),
        ( hh - ch,  hw),
        (-hh + ch,  hw),
        (-hh,       hw - ch),
        (-hh,      -hw + ch),
    ]
    rings = []
    for i in range(segs + 1):
        a = math.radians(a0_deg + (a1_deg - a0_deg) * i / float(segs))
        ca, sa = math.cos(a), math.sin(a)
        px = CX + ca * rx
        py = cy + sa * ry
        # Outward unit normal of ellipse
        nx, ny = ca / max(rx, 1e-4), sa / max(ry, 1e-4)
        nlen = math.hypot(nx, ny)
        nx, ny = nx / nlen, ny / nlen
        ring = [e2b(px + nx * dr, py + ny * dr, center_z + dz) for (dr, dz) in prof]
        rings.append(ring)
    obj = make_obj(name, bm_loft_rings(rings, True, True), mat, smooth=True)
    objs.append(obj)
    return obj


def bm_tube_path(pts, radius, segs=12, cap=True):
    rings = []
    t0 = (Vector(pts[1]) - Vector(pts[0])).normalized()
    ref = Vector((0, 0, 1)) if abs(t0.z) < 0.88 else Vector((1, 0, 0))
    u = t0.cross(ref).normalized()
    v = t0.cross(u).normalized()
    for i, p in enumerate(pts):
        p = Vector(p)
        if i == 0:
            t = t0
        elif i == len(pts) - 1:
            t = (p - Vector(pts[-2])).normalized()
        else:
            t = (Vector(pts[i + 1]) - Vector(pts[i - 1])).normalized()
        u = u - t * u.dot(t)
        if u.length_squared < 1e-6:
            ref2 = Vector((0, 0, 1)) if abs(t.z) < 0.88 else Vector((1, 0, 0))
            u = t.cross(ref2).normalized()
        else:
            u.normalize()
        v = t.cross(u).normalized()
        ring = []
        for s in range(segs):
            a = 2.0 * math.pi * s / segs
            ring.append(p + (u * math.cos(a) + v * math.sin(a)) * radius)
        rings.append(ring)
    return bm_loft_rings(rings, cap_start=cap, cap_end=cap)


def add_solid_curved_shell_e(objs, name, stations, mat, smooth=True):
    """Watertight thick-walled curved hull shell (`[(inner_ring_e, outer_ring_e), ...]`) -> 0 backface issues!"""
    bm = bmesh.new()
    n = len(stations[0][0])
    in_r, out_r = [], []
    for ir, orr in stations:
        in_r.append([bm.verts.new(e2b(*p)) for p in ir])
        out_r.append([bm.verts.new(e2b(*p)) for p in orr])
    bm.verts.ensure_lookup_table()
    # Open-arc loft along k = 0..n-2 with solid left/right edge caps & front/back end caps!
    for s in range(len(stations) - 1):
        o0, o1 = out_r[s], out_r[s + 1]
        i0, i1 = in_r[s], in_r[s + 1]
        for k in range(n - 1):
            bm.faces.new((o0[k], o0[k + 1], o1[k + 1], o1[k]))
            bm.faces.new((i0[k + 1], i0[k], i1[k], i1[k + 1]))
        # Side longitudinal caps (k=0 and k=n-1)
        bm.faces.new((i0[0], o0[0], o1[0], i1[0]))
        bm.faces.new((o0[-1], i0[-1], i1[-1], o1[-1]))
    # Fore & aft thickness edge caps
    for k in range(n - 1):
        bm.faces.new((out_r[0][k + 1], out_r[0][k], in_r[0][k], in_r[0][k + 1]))
        bm.faces.new((out_r[-1][k], out_r[-1][k + 1], in_r[-1][k + 1], in_r[-1][k]))
    bmesh.ops.recalc_face_normals(bm, faces=bm.faces)
    obj = make_obj(name, bm, mat, smooth=smooth)
    objs.append(obj)
    return obj


# ================================================================================================
# 2. PHOTOREAL CLOSE-UP CYCLES PBR MATERIALS (BRUSHED METAL, STITCHED LEATHER, LINEN, CHIPPED PAINT)
# ================================================================================================

def make_cockpit_pbr_mat(
    name,
    base_rgb,
    alt_rgb,
    rough=0.44,
    metal=0.25,
    bevel_rad=0.008,
    ao_dist=0.38,
    grain_scale=18.0,
    bump_str=0.16,
    wear_amt=0.22,
    crevice_dark=0.62,
    crev_rgb=(0.032, 0.032, 0.036),
    scuff_amt=0.18,
    aniso_stretch=(1.0, 1.0, 1.0),
    leather_cells=False,
    woven_cloth=False,
):
    """Feature-film close-up Cycles PBR shader calibrated for 0.25m–2.5m cockpit viewing distance."""
    mat = bpy.data.materials.new(name)
    mat.use_nodes = True
    nt = mat.node_tree
    nt.nodes.clear()

    out = nt.nodes.new("ShaderNodeOutputMaterial")
    bsdf = nt.nodes.new("ShaderNodeBsdfPrincipled")
    nt.links.new(bsdf.outputs["BSDF"], out.inputs["Surface"])

    tex_coord = nt.nodes.new("ShaderNodeTexCoord")
    geom = nt.nodes.new("ShaderNodeNewGeometry")

    # 16-sample ray-traced close-range Ambient Occlusion (pools darkly in every switch bezel, seam & bolt!)
    ao = nt.nodes.new("ShaderNodeAmbientOcclusion")
    ao.name = "ILM_AO"
    ao.samples = 16
    ao.inputs["Distance"].default_value = ao_dist

    # Anisotropic mapping for brushed titanium / woven linen / directional scuffs
    map_g = nt.nodes.new("ShaderNodeMapping")
    map_g.inputs["Scale"].default_value = aniso_stretch
    nt.links.new(tex_coord.outputs["Object"], map_g.inputs["Vector"])

    n1 = nt.nodes.new("ShaderNodeTexNoise")
    n1.inputs["Scale"].default_value = grain_scale
    n1.inputs["Detail"].default_value = 10.0
    n1.inputs["Roughness"].default_value = 0.64
    nt.links.new(map_g.outputs["Vector"], n1.inputs["Vector"])

    n2 = nt.nodes.new("ShaderNodeTexNoise")
    n2.inputs["Scale"].default_value = grain_scale * 4.2
    n2.inputs["Detail"].default_value = 8.0
    n2.inputs["Roughness"].default_value = 0.58
    nt.links.new(map_g.outputs["Vector"], n2.inputs["Vector"])

    # Macro wear / smudge / grease-handle variation
    n_macro = nt.nodes.new("ShaderNodeTexNoise")
    n_macro.inputs["Scale"].default_value = max(1.8, grain_scale * 0.22)
    n_macro.inputs["Detail"].default_value = 6.0
    n_macro.inputs["Roughness"].default_value = 0.60
    nt.links.new(tex_coord.outputs["Object"], n_macro.inputs["Vector"])

    # Base vs Alt material variation
    col_mix = nt.nodes.new("ShaderNodeMix")
    col_mix.data_type = "RGBA"
    col_mix.inputs["A"].default_value = (*srgb_to_lin(base_rgb), 1.0)
    col_mix.inputs["B"].default_value = (*srgb_to_lin(alt_rgb), 1.0)
    nt.links.new(n1.outputs["Fac"], col_mix.inputs["Factor"])

    # Subtle grime / smudge darkening variation across large panels
    scuff_ramp = nt.nodes.new("ShaderNodeValToRGB")
    scuff_ramp.color_ramp.elements[0].position = 0.28
    scuff_ramp.color_ramp.elements[0].color = (0.58, 0.55, 0.52, 1.0)
    scuff_ramp.color_ramp.elements[1].position = 0.72
    scuff_ramp.color_ramp.elements[1].color = (1.03, 1.02, 1.01, 1.0)
    nt.links.new(n_macro.outputs["Fac"], scuff_ramp.inputs["Fac"])

    scuff_mix = nt.nodes.new("ShaderNodeMix")
    scuff_mix.data_type = "RGBA"
    scuff_mix.blend_type = "MULTIPLY"
    scuff_mix.inputs["Factor"].default_value = scuff_amt
    nt.links.new(col_mix.outputs["Result"], scuff_mix.inputs["A"])
    nt.links.new(scuff_ramp.outputs["Color"], scuff_mix.inputs["B"])

    # Deep crevice oil/dust darkening driven by ray-traced AO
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
    crev_mix.inputs["B"].default_value = (*srgb_to_lin(crev_rgb), 1.0)
    nt.links.new(crev_pow.outputs[0], crev_mix.inputs["Factor"])
    nt.links.new(scuff_mix.outputs["Result"], crev_mix.inputs["A"])

    # Chipped bare-titanium edge wear along sharp convex bevel edges!
    pt_rng = nt.nodes.new("ShaderNodeMapRange")
    pt_rng.clamp = True
    pt_rng.inputs["From Min"].default_value = 0.512
    pt_rng.inputs["From Max"].default_value = 0.570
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
    albedo.inputs["B"].default_value = (*srgb_to_lin((0.72, 0.75, 0.80)), 1.0)
    nt.links.new(wear_fac.outputs[0], albedo.inputs["Factor"])
    nt.links.new(crev_mix.outputs["Result"], albedo.inputs["A"])
    nt.links.new(albedo.outputs["Result"], bsdf.inputs["Base Color"])

    # Physical Roughness with smudge/finger-oil breakup + shiny worn bevels + matte dust crevices
    r_rng = nt.nodes.new("ShaderNodeMapRange")
    r_rng.clamp = True
    r_rng.inputs["From Min"].default_value = 0.25
    r_rng.inputs["From Max"].default_value = 0.76
    r_rng.inputs["To Min"].default_value = max(0.08, rough - 0.14)
    r_rng.inputs["To Max"].default_value = min(0.94, rough + 0.14)
    nt.links.new(n_macro.outputs["Fac"], r_rng.inputs["Value"])

    r_crev = nt.nodes.new("ShaderNodeMix")
    r_crev.data_type = "FLOAT"
    r_crev.inputs["B"].default_value = 0.90
    nt.links.new(crev_pow.outputs[0], r_crev.inputs["Factor"])
    nt.links.new(r_rng.outputs["Result"], r_crev.inputs["A"])

    r_out = nt.nodes.new("ShaderNodeMix")
    r_out.name = "ILM_ROUGH"
    r_out.data_type = "FLOAT"
    r_out.inputs["B"].default_value = 0.20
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
    m_out.inputs["B"].default_value = 0.88
    nt.links.new(wear_fac.outputs[0], m_out.inputs["Factor"])
    nt.links.new(m_base.outputs["Result"], m_out.inputs["A"])
    nt.links.new(m_out.outputs["Result"], bsdf.inputs["Metallic"])

    # Cycles Ray-Traced Bevel + Surface Micro-Grain (optional Voronoi leather pores or woven linen!)
    bev = nt.nodes.new("ShaderNodeBevel")
    bev.samples = 4
    bev.inputs["Radius"].default_value = bevel_rad

    height_sock = n2.outputs["Fac"]
    if leather_cells:
        vor = nt.nodes.new("ShaderNodeTexVoronoi")
        vor.feature = "F1"
        vor.inputs["Scale"].default_value = grain_scale * 5.2
        nt.links.new(tex_coord.outputs["Object"], vor.inputs["Vector"])
        mix_h = nt.nodes.new("ShaderNodeMix")
        mix_h.data_type = "FLOAT"
        mix_h.inputs["Factor"].default_value = 0.55
        nt.links.new(n2.outputs["Fac"], mix_h.inputs["A"])
        nt.links.new(vor.outputs["Distance"], mix_h.inputs["B"])
        height_sock = mix_h.outputs["Result"]
    elif woven_cloth:
        w1 = nt.nodes.new("ShaderNodeTexWave")
        w1.wave_type = "BANDS"
        w1.bands_direction = "X"
        w1.inputs["Scale"].default_value = 64.0
        w1.inputs["Distortion"].default_value = 1.6
        nt.links.new(tex_coord.outputs["Object"], w1.inputs["Vector"])
        w2 = nt.nodes.new("ShaderNodeTexWave")
        w2.wave_type = "BANDS"
        w2.bands_direction = "Y"
        w2.inputs["Scale"].default_value = 64.0
        w2.inputs["Distortion"].default_value = 1.6
        nt.links.new(tex_coord.outputs["Object"], w2.inputs["Vector"])
        weave = nt.nodes.new("ShaderNodeMath")
        weave.operation = "MULTIPLY"
        nt.links.new(w1.outputs["Fac"], weave.inputs[0])
        nt.links.new(w2.outputs["Fac"], weave.inputs[1])
        mix_h = nt.nodes.new("ShaderNodeMix")
        mix_h.data_type = "FLOAT"
        mix_h.inputs["Factor"].default_value = 0.60
        nt.links.new(n2.outputs["Fac"], mix_h.inputs["A"])
        nt.links.new(weave.outputs[0], mix_h.inputs["B"])
        height_sock = mix_h.outputs["Result"]

    bmp = nt.nodes.new("ShaderNodeBump")
    bmp.inputs["Strength"].default_value = bump_str
    bmp.inputs["Distance"].default_value = 0.0045
    nt.links.new(height_sock, bmp.inputs["Height"])
    nt.links.new(bev.outputs["Normal"], bmp.inputs["Normal"])
    nt.links.new(bmp.outputs["Normal"], bsdf.inputs["Normal"])

    return mat


def make_cockpit_palette():
    return {
        # Riveted dark-gunmetal Dynamic-class Ebon Hawk bow canopy framing & structural struts
        "strut": make_cockpit_pbr_mat(
            "EH_CanopyGunmetal", (0.28, 0.30, 0.34), (0.19, 0.21, 0.24),
            rough=0.38, metal=0.74, bevel_rad=0.009, ao_dist=0.45, grain_scale=14.0,
            bump_str=0.16, wear_amt=0.34, scuff_amt=0.28, aniso_stretch=(1.0, 2.8, 1.0),
        ),
        # Matte anti-glare charcoal flight deck console & glare-shield steel
        "dash": make_cockpit_pbr_mat(
            "EH_DashCharcoal", (0.135, 0.145, 0.165), (0.092, 0.100, 0.115),
            rough=0.56, metal=0.36, bevel_rad=0.006, ao_dist=0.35, grain_scale=22.0,
            bump_str=0.14, wear_amt=0.20, scuff_amt=0.22,
        ),
        # Canonical warm weathered Corellian cream-beige interior padded bulkheads (003ebo Ebon Hawk!)
        "bulkhead": make_cockpit_pbr_mat(
            "EH_CorellianCream", (0.60, 0.56, 0.48), (0.47, 0.44, 0.37),
            rough=0.58, metal=0.12, bevel_rad=0.009, ao_dist=0.48, grain_scale=10.0,
            bump_str=0.18, wear_amt=0.14, scuff_amt=0.28, crev_rgb=(0.14, 0.12, 0.10),
        ),
        # Scuffed worn Corellian metallic center deck walkway plates
        "deck_walkway": make_cockpit_pbr_mat(
            "EH_DeckWalkway", (0.27, 0.28, 0.30), (0.18, 0.185, 0.20),
            rough=0.48, metal=0.64, bevel_rad=0.006, ao_dist=0.42, grain_scale=16.0,
            bump_str=0.20, wear_amt=0.34, scuff_amt=0.36,
        ),
        # Ebon Hawk signature weathered crimson-rust Corellian hull trim & stripes
        "crimson": make_cockpit_pbr_mat(
            "EH_CrimsonRust", (0.54, 0.15, 0.11), (0.38, 0.10, 0.08),
            rough=0.48, metal=0.24, bevel_rad=0.008, ao_dist=0.40, grain_scale=12.0,
            bump_str=0.16, wear_amt=0.28, scuff_amt=0.26,
        ),
        # Weathered Corellian exterior hull armor (warm off-white/cream-grey bow mandibles)
        "ext_hull": make_cockpit_pbr_mat(
            "EH_ExteriorHull", (0.64, 0.61, 0.55), (0.48, 0.46, 0.41),
            rough=0.50, metal=0.28, bevel_rad=0.018, ao_dist=0.75, grain_scale=4.5,
            bump_str=0.24, wear_amt=0.32, scuff_amt=0.34,
        ),
        # Stitched weathered dark espresso-saddle leather (Right co-pilot seat & armrests!)
        "leather": make_cockpit_pbr_mat(
            "EH_SaddleLeather", (0.23, 0.135, 0.085), (0.14, 0.082, 0.052),
            rough=0.50, metal=0.02, bevel_rad=0.007, ao_dist=0.32, grain_scale=28.0,
            bump_str=0.24, wear_amt=0.08, scuff_amt=0.20, leather_cells=True,
        ),
        # Dark charcoal quilted headrest & padded glare-shield leather
        "pad_dark": make_cockpit_pbr_mat(
            "EH_DarkQuiltedPad", (0.155, 0.148, 0.142), (0.105, 0.100, 0.096),
            rough=0.64, metal=0.03, bevel_rad=0.007, ao_dist=0.32, grain_scale=26.0,
            bump_str=0.22, wear_amt=0.06, scuff_amt=0.16, leather_cells=True,
        ),
        # Machined brushed aluminum / chrome (toggle switches, rivets, knobs, hyperdrive levers, collars)
        "chrome": make_cockpit_pbr_mat(
            "EH_BrushedAlum", (0.78, 0.80, 0.84), (0.62, 0.65, 0.70),
            rough=0.22, metal=0.90, bevel_rad=0.0035, ao_dist=0.22, grain_scale=34.0,
            bump_str=0.08, wear_amt=0.10, scuff_amt=0.14, aniso_stretch=(3.2, 1.0, 1.0),
        ),
        # Warm brushed Corellian brass / bronze (3D radar dish, System Map 4-claw emitter, yoke emblem)
        "brass": make_cockpit_pbr_mat(
            "EH_CorellianBrass", (0.78, 0.57, 0.27), (0.58, 0.39, 0.17),
            rough=0.28, metal=0.86, bevel_rad=0.004, ao_dist=0.25, grain_scale=28.0,
            bump_str=0.10, wear_amt=0.14, scuff_amt=0.18,
        ),
        # Ribbed dark rubberized hoses, braided conduits, glazing gaskets & yoke grip wrap
        "rubber": make_cockpit_pbr_mat(
            "EH_RubberConduit", (0.080, 0.084, 0.094), (0.050, 0.054, 0.062),
            rough=0.76, metal=0.06, bevel_rad=0.004, ao_dist=0.24, grain_scale=44.0,
            bump_str=0.24, wear_amt=0.04, scuff_amt=0.12,
        ),
        # Recessed dark reflective CRT / holo well glass backing
        "crt_well": make_cockpit_pbr_mat(
            "EH_CrtWell", (0.014, 0.024, 0.030), (0.008, 0.015, 0.020),
            rough=0.14, metal=0.10, bevel_rad=0.003, ao_dist=0.18, grain_scale=20.0,
            bump_str=0.04, wear_amt=0.0, scuff_amt=0.08,
        ),
        # Atton Rand (p_attonbb) lifelike bare human skin (fingers, thumb, knuckle bridge)
        "atton_skin": make_cockpit_pbr_mat(
            "Atton_BareSkin", (0.83, 0.63, 0.50), (0.74, 0.54, 0.42),
            rough=0.52, metal=0.0, bevel_rad=0.0015, ao_dist=0.06, grain_scale=76.0,
            bump_str=0.045, wear_amt=0.0, scuff_amt=0.06, crevice_dark=0.18, crev_rgb=(0.48, 0.27, 0.20),
        ),
        # Atton Rand subtle natural fingernails
        "atton_nail": make_cockpit_pbr_mat(
            "Atton_Fingernail", (0.88, 0.74, 0.65), (0.80, 0.65, 0.56),
            rough=0.30, metal=0.0, bevel_rad=0.001, ao_dist=0.04, grain_scale=80.0,
            bump_str=0.01, wear_amt=0.0, scuff_amt=0.0, crevice_dark=0.10, crev_rgb=(0.58, 0.42, 0.34),
        ),
        # Atton Rand canonical fingerless oxblood/burgundy suede leather gauntlets
        "atton_gauntlet": make_cockpit_pbr_mat(
            "Atton_OxbloodGauntlet", (0.37, 0.165, 0.122), (0.25, 0.105, 0.078),
            rough=0.60, metal=0.01, bevel_rad=0.003, ao_dist=0.18, grain_scale=42.0,
            bump_str=0.22, wear_amt=0.05, scuff_amt=0.16, crevice_dark=0.38,
            crev_rgb=(0.11, 0.040, 0.028), leather_cells=True,
        ),
        # Atton Rand darker suede rolled edge / cuff stitching trim
        "atton_gauntlet_trim": make_cockpit_pbr_mat(
            "Atton_GauntletTrim", (0.21, 0.095, 0.075), (0.14, 0.060, 0.048),
            rough=0.66, metal=0.01, bevel_rad=0.002, ao_dist=0.16, grain_scale=52.0,
            bump_str=0.18, wear_amt=0.03, scuff_amt=0.10, crevice_dark=0.45, crev_rgb=(0.07, 0.026, 0.020),
        ),
        # Atton Rand billowy pleated light-grey / warm off-white woven linen smuggler shirt sleeves!
        "atton_shirt": make_cockpit_pbr_mat(
            "Atton_LinenSleeve", (0.64, 0.62, 0.585), (0.51, 0.49, 0.46),
            rough=0.84, metal=0.0, bevel_rad=0.004, ao_dist=0.26, grain_scale=48.0,
            bump_str=0.20, wear_amt=0.0, scuff_amt=0.12, crevice_dark=0.44,
            crev_rgb=(0.24, 0.23, 0.215), woven_cloth=True,
        ),
    }


# ================================================================================================
# 3. MULTI-ZONE CYCLES HIP GPU PBR BAKER (SHARED BY COCKPIT, YOKE & ATTON ARMS)
# ================================================================================================

def bake_zone_mesh(zone_name, zone_objs, all_emissive_objs, res=2048):
    t0 = time.time()
    for o in zone_objs:
        apply_all_modifiers(o)
        set_sharp_auto_smooth(o, 36.0)

    bpy.ops.object.select_all(action="DESELECT")
    for o in zone_objs:
        o.select_set(True)
    hero = zone_objs[0]
    hero.name = zone_name
    bpy.context.view_layer.objects.active = hero
    if len(zone_objs) > 1:
        bpy.ops.object.join()

    bpy.ops.object.mode_set(mode="EDIT")
    bpy.ops.mesh.select_all(action="SELECT")
    bpy.ops.uv.smart_project(angle_limit=math.radians(66.0), island_margin=0.003, area_weight=0.0)
    bpy.ops.object.mode_set(mode="OBJECT")

    for eo in all_emissive_objs:
        eo.hide_render = True

    def create_img(name, non_color=False):
        im = bpy.data.images.new(name, width=res, height=res, alpha=False, float_buffer=False)
        im.colorspace_settings.name = "Non-Color" if non_color else "sRGB"
        return im

    img_albedo = create_img(f"{zone_name}_albedo", False)
    img_orm = create_img(f"{zone_name}_orm", True)
    img_normal = create_img(f"{zone_name}_normal", True)

    def set_bake_target(img, mode=None):
        for mat in hero.data.materials:
            if mat is None or not mat.use_nodes:
                continue
            nt = mat.node_tree
            out = next((n for n in nt.nodes if n.type == "OUTPUT_MATERIAL"), None)
            bsdf = next((n for n in nt.nodes if n.type == "BSDF_PRINCIPLED"), None)
            if out is None or bsdf is None:
                continue
            for old_name in ("BAKE_TARGET", "BAKE_EMIT", "BAKE_ORM_COMB"):
                old = nt.nodes.get(old_name)
                if old:
                    nt.nodes.remove(old)
            tn = nt.nodes.new("ShaderNodeTexImage")
            tn.name = "BAKE_TARGET"
            tn.image = img
            nt.nodes.active = tn
            if mode == "ALBEDO":
                em_n = nt.nodes.new("ShaderNodeEmission")
                em_n.name = "BAKE_EMIT"
                al_n = nt.nodes.get("ILM_ALBEDO")
                if al_n:
                    nt.links.new(al_n.outputs["Result"], em_n.inputs["Color"])
                else:
                    em_n.inputs["Color"].default_value = bsdf.inputs["Base Color"].default_value
                nt.links.new(em_n.outputs["Emission"], out.inputs["Surface"])
            elif mode == "ORM":
                em_n = nt.nodes.new("ShaderNodeEmission")
                em_n.name = "BAKE_EMIT"
                comb = nt.nodes.new("ShaderNodeCombineColor")
                comb.name = "BAKE_ORM_COMB"
                ao_n, r_n, m_n = nt.nodes.get("ILM_AO"), nt.nodes.get("ILM_ROUGH"), nt.nodes.get("ILM_METAL")
                if ao_n:
                    nt.links.new(ao_n.outputs["AO"], comb.inputs["Red"])
                else:
                    comb.inputs["Red"].default_value = 1.0
                if r_n:
                    nt.links.new(r_n.outputs["Result"], comb.inputs["Green"])
                else:
                    comb.inputs["Green"].default_value = bsdf.inputs["Roughness"].default_value
                if m_n:
                    nt.links.new(m_n.outputs["Result"], comb.inputs["Blue"])
                else:
                    comb.inputs["Blue"].default_value = bsdf.inputs["Metallic"].default_value
                nt.links.new(comb.outputs["Color"], em_n.inputs["Color"])
                nt.links.new(em_n.outputs["Emission"], out.inputs["Surface"])
            else:
                nt.links.new(bsdf.outputs["BSDF"], out.inputs["Surface"])

    bpy.ops.object.select_all(action="DESELECT")
    hero.select_set(True)
    bpy.context.view_layer.objects.active = hero

    bpy.context.scene.cycles.samples = 4
    set_bake_target(img_albedo, "ALBEDO")
    bpy.ops.object.bake(type="EMIT")

    bpy.context.scene.cycles.samples = 16
    set_bake_target(img_orm, "ORM")
    bpy.ops.object.bake(type="EMIT")

    bpy.context.scene.cycles.samples = 4
    set_bake_target(img_normal, None)
    bpy.ops.object.bake(type="NORMAL", normal_space="TANGENT")

    for im in (img_albedo, img_orm, img_normal):
        im.pack()

    bmat = bpy.data.materials.new(f"{zone_name}_BakedPBR")
    bmat.use_nodes = True
    nt = bmat.node_tree
    nt.nodes.clear()
    out = nt.nodes.new("ShaderNodeOutputMaterial")
    bsdf = nt.nodes.new("ShaderNodeBsdfPrincipled")
    nt.links.new(bsdf.outputs["BSDF"], out.inputs["Surface"])

    n_alb = nt.nodes.new("ShaderNodeTexImage")
    n_alb.image = img_albedo
    n_orm = nt.nodes.new("ShaderNodeTexImage")
    n_orm.image = img_orm
    sep = nt.nodes.new("ShaderNodeSeparateColor")
    nt.links.new(n_orm.outputs["Color"], sep.inputs["Color"])
    nt.links.new(n_alb.outputs["Color"], bsdf.inputs["Base Color"])
    nt.links.new(sep.outputs["Green"], bsdf.inputs["Roughness"])
    nt.links.new(sep.outputs["Blue"], bsdf.inputs["Metallic"])

    ng_name = "glTF Material Output"
    ng = bpy.data.node_groups.get(ng_name)
    if ng is None:
        ng = bpy.data.node_groups.new(ng_name, "ShaderNodeTree")
        ng.interface.new_socket(name="Occlusion", in_out="INPUT", socket_type="NodeSocketFloat")
    gltf_out = nt.nodes.new("ShaderNodeGroup")
    gltf_out.node_tree = ng
    nt.links.new(sep.outputs["Red"], gltf_out.inputs["Occlusion"])

    n_nrm = nt.nodes.new("ShaderNodeTexImage")
    n_nrm.image = img_normal
    nrm_map = nt.nodes.new("ShaderNodeNormalMap")
    nrm_map.inputs["Strength"].default_value = 1.0
    nt.links.new(n_nrm.outputs["Color"], nrm_map.inputs["Color"])
    nt.links.new(nrm_map.outputs["Normal"], bsdf.inputs["Normal"])

    hero.data.materials.clear()
    hero.data.materials.append(bmat)

    for eo in all_emissive_objs:
        eo.hide_render = False

    print(f"  [BAKED] {zone_name}: {len(hero.data.polygons)} polys @ {res}px in {time.time() - t0:.1f}s")
    return hero


def group_emissive_objects(extra_objs):
    for eo in extra_objs:
        apply_all_modifiers(eo)
    by_mat = {}
    for eo in extra_objs:
        mname = eo.data.materials[0].name if eo.data.materials else "Emissive_Default"
        by_mat.setdefault(mname, []).append(eo)
    grouped = []
    for mname, group in by_mat.items():
        bpy.ops.object.select_all(action="DESELECT")
        for g in group:
            g.select_set(True)
        head = group[0]
        head.name = mname
        bpy.context.view_layer.objects.active = head
        if len(group) > 1:
            bpy.ops.object.join()
        grouped.append(head)
    return grouped


# ================================================================================================
# 4. ASSET 1: PHOTOREAL LEFT-SEAT CANONICAL DYNAMIC-CLASS EBON HAWK COCKPIT (`ebon_hawk_cockpit.glb`)
# ================================================================================================

def build_ebon_hawk_cockpit(out_path, res=2048):
    reset_scene()
    pal = make_cockpit_palette()

    # 3 Dedicated High-Res PBR Zones -> Effective ~3.5K-4K interior texel density!
    deck_objs = []    # Console, glare-shield, throttle bay, center pedestal, brass emitters, overhead switches
    cabin_objs = []   # Heavy gunmetal canopy framing, curved cream-beige ceiling/bulkheads, walkway, RIGHT co-pilot seat & navicomputer
    ext_objs = []     # Symmetric exterior weathered Ebon Hawk bow mandibles, crimson armor & heavy laser cannons
    extra_objs = []   # Crisp calibrated HDR emissive indicators, annunciators & co-pilot cyan holo-grid!

    em_cyan = make_emissive_material("Emissive_ConsoleCyan", (0.14, 0.86, 1.00), 1.85)
    em_cyan_dim = make_emissive_material("Emissive_DimConsoleCyan", (0.04, 0.30, 0.42), 0.85)
    em_amber = make_emissive_material("Emissive_ConsoleAmber", (1.00, 0.56, 0.10), 1.95)
    em_green = make_emissive_material("Emissive_ConsoleGreen", (0.16, 0.92, 0.38), 1.80)
    em_red = make_emissive_material("Emissive_ConsoleRed", (1.00, 0.16, 0.10), 2.10)
    em_ivory = make_emissive_material("Emissive_ConsoleIvory", (0.96, 0.86, 0.62), 1.60)

    def canopy_pt(z_e, rx, ry, cy, ang_deg):
        a = math.radians(ang_deg)
        return (CX + math.cos(a) * rx, cy + math.sin(a) * ry, z_e)

    # --------------------------------------------------------------------------------------------
    # A. CANONICAL DYNAMIC-CLASS EBON HAWK ENCLOSED TUBULAR CANOPY & RIVETED GUNMETAL MULLIONS
    # --------------------------------------------------------------------------------------------
    # 1. Solid Curved Upper Ceiling Shell (warm Corellian cream-beige interior + dark gunmetal exterior!)
    #    Covers upper canopy roof (`ang = 44..136 deg`) cleanly from forward brow (`z=-1.26`) to aft bulkhead (`z=+0.86`)!
    ceil_stations = []
    for z_st, rx, ry, cy in (
        (-1.26, 1.44, 0.74, 0.04),
        (-0.34, 1.50, 0.82, 0.03),
        ( 0.86, 1.54, 0.86, 0.02),
    ):
        ir = [canopy_pt(z_st, rx, ry, cy, 42.0 + 96.0 * k / 12.0) for k in range(13)]
        orr = [canopy_pt(z_st, rx + 0.09, ry + 0.09, cy, 42.0 + 96.0 * k / 12.0) for k in range(13)]
        ceil_stations.append((ir, orr))
    add_solid_curved_shell_e(cabin_objs, "CanopyCeilingHull", ceil_stations, pal["bulkhead"], smooth=True)

    # 2. Solid Lower Enclosed Bow & Side Hull Apron (`ang = -44..-10 deg` and `190..224 deg`)
    #    PLUS Fully Enclosed Rear Cabin Sidewalls (`z = -0.34 .. +0.86`, `ang = -14..+46` & `134..194`)
    #    so the panoramic wrap-around canopy ends cleanly at MidArch behind both seats just like 003ebo!
    for side_tag, a_start, a_end in (("Stbd", -44.0, -10.0), ("Port", 190.0, 224.0)):
        side_st = []
        for z_st, rx, ry, cy in (
            (-1.68, 1.42, 0.72, 0.04),
            (-0.34, 1.50, 0.82, 0.03),
            ( 0.86, 1.54, 0.86, 0.02),
        ):
            ir = [canopy_pt(z_st, rx, ry, cy, a_start + (a_end - a_start) * k / 6.0) for k in range(7)]
            orr = [canopy_pt(z_st, rx + 0.11, ry + 0.11, cy, a_start + (a_end - a_start) * k / 6.0) for k in range(7)]
            side_st.append((ir, orr))
        add_solid_curved_shell_e(cabin_objs, f"LowerHullApron_{side_tag}", side_st, pal["bulkhead"], smooth=True)
    for side_tag, a_start, a_end in (("StbdRear", -14.0, 46.0), ("PortRear", 134.0, 194.0)):
        rear_st = []
        for z_st, rx, ry, cy in (
            (-0.34, 1.50, 0.82, 0.03),
            ( 0.26, 1.52, 0.84, 0.025),
            ( 0.86, 1.54, 0.86, 0.02),
        ):
            ir = [canopy_pt(z_st, rx, ry, cy, a_start + (a_end - a_start) * k / 8.0) for k in range(9)]
            orr = [canopy_pt(z_st, rx + 0.11, ry + 0.11, cy, a_start + (a_end - a_start) * k / 8.0) for k in range(9)]
            rear_st.append((ir, orr))
        add_solid_curved_shell_e(cabin_objs, f"RearCabinWall_{side_tag}", rear_st, pal["bulkhead"], smooth=True)
    # Recessed cream-beige & crimson bulkhead accent ribs inside the enclosed rear sidewalls!
    for sgn, stag in ((-1.0, "Port"), (1.0, "Stbd")):
        for ri, ry_off in enumerate((-0.08, 0.14, 0.36)):
            add_box_e(cabin_objs, f"RearSidePad_{stag}_{ri}", (sgn * 1.43, ry_off, 0.26), (0.032, 0.082, 0.50), (0, 0, sgn * (0.28 + ri * 0.16)), pal["pad_dark"] if ri == 1 else pal["bulkhead"], bevel_w=0.010)
    # Subtle warm Corellian corridor backlight strip behind the aft octagonal doorway arch!
    add_box_e(extra_objs, "AftCorridorBacklight", (CX, 0.56, 1.04), (0.34, 0.022, 0.018), (0, 0, 0), em_ivory, bevel_w=0.0)
    # Enclosed forward lower nose bow skirt sealing under the curved glare shield (`z = -1.68..-1.40`)
    add_box_e(cabin_objs, "FwdLowerBulkhead", (CX, -0.66, -1.62), (1.38, 0.30, 0.08), (0.14, 0, 0), pal["dash"], bevel_w=0.012)

    # 3. Smooth Continuously Lofted Chamfered Dark-Gunmetal Canopy Frame Arches (ZERO blocky miter seams!)
    for hoop_tag, z_h, rx, ry, cy, hw, hh, a0_tot, a1_tot in (
        ("FwdHoop",  -1.66, 1.42, 0.72, 0.04, 0.044, 0.036, -16.0, 196.0),
        ("BrowHoop", -1.26, 1.44, 0.74, 0.04, 0.036, 0.030,  20.0, 160.0),
        ("MidArch",  -0.34, 1.48, 0.81, 0.03, 0.052, 0.044, -22.0, 202.0),
        ("AftArch",   0.80, 1.52, 0.85, 0.02, 0.058, 0.048, -26.0, 206.0),
    ):
        add_swept_arch_e(cabin_objs, hoop_tag, z_h, rx, ry, cy, hw, hh, a0_tot, a1_tot, 28, pal["strut"])

    # 4. Iconic Symmetric Radial *Ebon Hawk* Canopy Struts (Unobstructed panoramic center + wide pilot view!)
    #    Heavy beveled dark-gunmetal mullions with riveted flange plates, inner rubber seals & braided conduits!
    strut_specs = [
        (-12.0, 0.042, True,  "StbdSill"),
        ( 22.0, 0.044, True,  "StbdAPillar"),
        ( 56.0, 0.032, False, "StbdUpperRib"),
        (124.0, 0.032, False, "PortUpperRib"),
        (158.0, 0.044, True,  "PortAPillar"),
        (192.0, 0.042, True,  "PortSill"),
    ]
    for ang, thick, has_conduit, stag in strut_specs:
        p_fwd = canopy_pt(-1.66, 1.42, 0.72, 0.04, ang)
        p_mid = canopy_pt(-0.34, 1.48, 0.81, 0.03, ang)
        p_aft = canopy_pt( 0.80, 1.52, 0.85, 0.02, ang)
        ar = math.radians(ang)
        up_h = (math.cos(ar), math.sin(ar), 0.0)
        add_beam_between_e(cabin_objs, f"StrutFwd_{stag}", p_mid, p_fwd, thick * 0.88, thick * 1.15, pal["strut"], up_hint_e=up_h, bevel_w=0.006)
        add_beam_between_e(cabin_objs, f"StrutAft_{stag}", p_aft, p_mid, thick * 0.96, thick * 1.25, pal["strut"], up_hint_e=up_h, bevel_w=0.006)
        # Subtle exterior crimson-rust Ebon Hawk hull trim flange along the forward A-pillars!
        if "APillar" in stag:
            pf_o = canopy_pt(-1.62, 1.48, 0.76, 0.04, ang)
            pm_o = canopy_pt(-0.42, 1.54, 0.85, 0.03, ang)
            add_beam_between_e(cabin_objs, f"StrutCrimson_{stag}", pm_o, pf_o, 0.022, 0.016, pal["crimson"], up_hint_e=up_h, bevel_w=0.004)
        # Machined steel rivet gusset brackets along the strut (authentic bolted Corellian framing!)
        for t in (0.28, 0.64):
            q0 = Vector(p_mid).lerp(Vector(p_fwd), t - 0.028)
            q1 = Vector(p_mid).lerp(Vector(p_fwd), t + 0.028)
            add_beam_between_e(cabin_objs, f"StrutRivet_{stag}_{int(t*100)}", q0, q1, thick * 1.05, thick * 1.22, pal["chrome"], up_hint_e=up_h, bevel_w=0.003)
        if has_conduit:
            sgn = 1.0 if ang < 90.0 else -1.0
            pts_c = [
                e2b(p_mid[0] - sgn * 0.036, p_mid[1] - 0.024, p_mid[2]),
                e2b((p_mid[0] + p_fwd[0]) * 0.5 - sgn * 0.034, (p_mid[1] + p_fwd[1]) * 0.5 - 0.022, (p_mid[2] + p_fwd[2]) * 0.5),
                e2b(p_fwd[0] - sgn * 0.030, p_fwd[1] - 0.018, p_fwd[2]),
            ]
            cabin_objs.append(make_obj(f"StrutConduit_{stag}", bm_tube_path(pts_c, 0.011, 8), pal["rubber"]))

    # --------------------------------------------------------------------------------------------
    # B. ENCLOSED CABIN FLOOR, SCUFFED CENTER DECK WALKWAY, SIDEWALLS & AFT 003EBO DOORWAY ARCH
    # --------------------------------------------------------------------------------------------
    add_box_e(cabin_objs, "CabinFloorBase", (CX, -0.94, -0.32), (1.58, 0.05, 1.32), (0, 0, 0), pal["dash"], bevel_w=0.008)
    # Scuffed Corellian metallic center deck walkway leading aft between pilot & co-pilot seats!
    add_box_e(cabin_objs, "CenterWalkwayPlate", (CX, -0.885, 0.24), (0.32, 0.012, 0.64), (0, 0, 0), pal["deck_walkway"], bevel_w=0.004)
    for wz in (-0.28, -0.06, 0.16, 0.38, 0.60):
        add_box_e(cabin_objs, f"WalkTread_{wz:.2f}", (CX, -0.870, wz), (0.26, 0.006, 0.028), (0, 0, 0), pal["strut"], bevel_w=0.002)
    for fx in (-1.05, -0.68, 0.68, 1.05):
        add_box_e(cabin_objs, f"FloorRib_{fx:.2f}", (fx, -0.885, -0.22), (0.042, 0.009, 1.10), (0, 0, 0), pal["strut"], bevel_w=0.003)

    # Port & Starboard Curved Lower Interior Sidewalls, Cream-Beige Bulkhead Trim, Crimson Stripe & Leather Elbow Bolsters!
    for sgn, stag in ((-1.0, "Port"), (1.0, "Stbd")):
        add_box_e(cabin_objs, f"{stag}WallPanel", (sgn * 1.40, -0.62, -0.24), (0.065, 0.28, 1.14), (0, 0, -sgn * 0.15), pal["bulkhead"], bevel_w=0.010)
        add_box_e(cabin_objs, f"{stag}SillCap", (sgn * 1.35, -0.34, -0.28), (0.060, 0.022, 1.12), (0, 0, -sgn * 0.06), pal["strut"], bevel_w=0.007)
        add_box_e(cabin_objs, f"{stag}CrimsonStripe", (sgn * 1.31, -0.39, -0.30), (0.018, 0.032, 1.04), (0, 0, -sgn * 0.14), pal["crimson"], bevel_w=0.004)
        add_box_e(cabin_objs, f"{stag}ArmBolster", (sgn * 1.24, -0.48, -0.10), (0.068, 0.040, 0.48), (0, 0, 0.0), pal["leather"], bevel_w=0.014)

    # Canonical *Ebon Hawk* (`003ebo`) Aft Bulkhead Wall with Quilted Cream-Beige Acoustic Pads & Octagonal Corridor Doorway!
    add_box_e(cabin_objs, "AftWallPort", (-0.96, -0.06, 0.84), (0.56, 0.88, 0.07), (0, 0, 0), pal["bulkhead"], bevel_w=0.012)
    add_box_e(cabin_objs, "AftWallStbd", ( 0.96, -0.06, 0.84), (0.56, 0.88, 0.07), (0, 0, 0), pal["bulkhead"], bevel_w=0.012)
    add_box_e(cabin_objs, "AftWallLintel", (CX, 0.64, 0.84), (0.52, 0.24, 0.07), (0, 0, 0), pal["bulkhead"], bevel_w=0.012)
    # Recessed darkened corridor depth behind the aft doorway arch (so looking back reveals real ship depth!)
    add_box_e(cabin_objs, "AftDoorBackstop", (CX, -0.10, 1.12), (0.54, 0.84, 0.05), (0, 0, 0), pal["dash"], bevel_w=0.008)
    for sgn in (-1.0, 1.0):
        add_box_e(cabin_objs, f"AftDoorJamb_{sgn:+.0f}", (sgn * 0.42, -0.18, 0.80), (0.055, 0.72, 0.09), (0, 0, 0), pal["strut"], bevel_w=0.008)
        add_box_e(cabin_objs, f"AftDoorChamfer_{sgn:+.0f}", (sgn * 0.30, 0.48, 0.80), (0.050, 0.20, 0.09), (0, 0, sgn * 0.78), pal["crimson"], bevel_w=0.006)
        # Quilted cream-beige & charcoal acoustic bulkhead pads behind BOTH seats!
        for i in range(4):
            add_box_e(cabin_objs, f"AftPad_{sgn:+.0f}_{i}", (sgn * 0.96, -0.34 + i * 0.22, 0.76), (0.42, 0.085, 0.032), (0, 0, 0), pal["pad_dark"] if i % 2 == 0 else pal["bulkhead"], bevel_w=0.012)
    # Glowing cyan door control keypad on starboard aft doorway jamb
    add_box_e(cabin_objs, "AftDoorPad", (0.52, -0.06, 0.76), (0.048, 0.080, 0.022), (0, 0, 0), pal["dash"], bevel_w=0.004)
    add_box_e(extra_objs, "AftDoorPadGlow", (0.52, -0.04, 0.738), (0.028, 0.036, 0.004), (0, 0, 0), em_cyan, bevel_w=0.0)

    # --------------------------------------------------------------------------------------------
    # C. OVERHEAD ILLUMINATED BREAKER / ANNUNCIATOR BANK (`HYPERDRIVE / DEFLECTORS / ENGINES / WEAPONS`)
    # --------------------------------------------------------------------------------------------
    oh_rot = (0.24, 0.0, 0.0)
    add_box_e(deck_objs, "OverheadConsole", (CX, 0.700, -0.92), (1.06, 0.048, 0.34), oh_rot, pal["dash"], bevel_w=0.010)
    add_box_e(deck_objs, "OverheadTrimBar", (CX, 0.738, -1.22), (1.04, 0.028, 0.058), (0.28, 0, 0), pal["strut"], bevel_w=0.006)
    add_box_e(deck_objs, "OverheadCrimsonAccent", (CX, 0.692, -1.24), (0.98, 0.012, 0.020), (0.28, 0, 0), pal["crimson"], bevel_w=0.003)
    # Interior curved acoustic ceiling ribs spanning aft behind the overhead console
    for rz in (-0.30, 0.06, 0.42):
        add_box_e(cabin_objs, f"CeilAcousticRib_{rz:.2f}", (CX, 0.80, rz), (1.04, 0.032, 0.065), (0, 0, 0), pal["pad_dark"], bevel_w=0.012)

    # 4 Dedicated Backlit Corellian Annunciator Modules (`HYPERDRIVE` / `DEFLECTORS` / `ENGINES` / `WEAPONS`)!
    annunc_specs = [
        (-0.78, "Hyperdrive", em_amber),
        (-0.26, "Deflectors", em_cyan),
        ( 0.26, "Engines",    em_green),
        ( 0.78, "Weapons",    em_red),
    ]
    for ax, atag, amat in annunc_specs:
        add_box_e(deck_objs, f"AnnuncBox_{atag}", (ax, 0.654, -1.06), (0.185, 0.016, 0.044), oh_rot, pal["strut"], bevel_w=0.003)
        add_box_e(deck_objs, f"AnnuncWell_{atag}", (ax, 0.640, -1.06), (0.165, 0.006, 0.030), oh_rot, pal["crt_well"], bevel_w=0.001)
        for ti in (-1, 0, 1):
            add_box_e(extra_objs, f"AnnuncGlow_{atag}_{ti}", (ax + ti * 0.052, 0.634, -1.06), (0.020, 0.004, 0.018), oh_rot, amat, bevel_w=0.0)
        for csgn in (-1.0, 1.0):
            add_box_e(deck_objs, f"AnnuncGuard_{atag}_{csgn:+.0f}", (ax + csgn * 0.175, 0.640, -1.06), (0.006, 0.022, 0.036), oh_rot, pal["chrome"], bevel_w=0.001)

    # 12 Physical Beveled Machined Chrome Toggle Switches + Guarded Rocker Switches across overhead bank!
    sw_colors = [em_amber, em_cyan, em_ivory, em_green, em_cyan, em_amber, em_red, em_cyan, em_green, em_ivory, em_amber, em_cyan]
    for si in range(12):
        sx = -0.88 + si * 0.160
        add_box_e(deck_objs, f"OhSwBase_{si}", (sx, 0.664, -0.86), (0.020, 0.010, 0.022), oh_rot, pal["chrome"], bevel_w=0.002)
        add_cyl_e(deck_objs, f"OhToggle_{si}", (sx, 0.668, -0.86), (sx, 0.624, -0.842), 0.005, 0.0035, segs=8, mat=pal["chrome"])
        add_box_e(deck_objs, f"OhSwGuard_{si}", (sx + 0.020, 0.646, -0.86), (0.004, 0.020, 0.022), oh_rot, pal["strut"], bevel_w=0.001)
        add_box_e(extra_objs, f"OhSwLed_{si}", (sx, 0.652, -0.78), (0.014, 0.004, 0.008), oh_rot, sw_colors[si], bevel_w=0.0)

    # --------------------------------------------------------------------------------------------
    # D. SILKY-SMOOTH CURVED CORELLIAN GLARE-SHIELD & RECESSED DUAL-SEAT INSTRUMENT BAY (`CX = 0.00`)
    # --------------------------------------------------------------------------------------------
    glare_rings, trim_rings, bay_rings = [], [], []
    n_curve = 30
    for i in range(n_curve + 1):
        t = i / n_curve
        x = -1.40 + t * 2.80
        d = x / 1.40
        z_front = -1.56 + d * d * 0.30
        z_lip = -1.18 + d * d * 0.24
        z_knee = -0.86 + d * d * 0.16
        glare_rings.append([
            e2b(x, -0.355, z_front),
            e2b(x, -0.308, z_front + 0.08),
            e2b(x, -0.294, z_lip),
            e2b(x, -0.335, z_lip + 0.02),
            e2b(x, -0.385, z_front + 0.04),
        ])
        trim_rings.append([
            e2b(x, -0.293, z_lip - 0.015),
            e2b(x, -0.288, z_lip + 0.008),
            e2b(x, -0.303, z_lip + 0.014),
            e2b(x, -0.307, z_lip - 0.015),
        ])
        bay_rings.append([
            e2b(x, -0.365, z_lip - 0.06),
            e2b(x, -0.455, z_lip + 0.12),
            e2b(x, -0.505, z_knee),
            e2b(x, -0.740, z_knee - 0.04),
            e2b(x, -0.740, z_front + 0.04),
            e2b(x, -0.385, z_front + 0.04),
        ])
    deck_objs.append(make_obj("GlareShieldSmooth", bm_loft_rings(glare_rings, True, True), pal["pad_dark"], smooth=True))
    deck_objs.append(make_obj("GlareCrimsonSmooth", bm_loft_rings(trim_rings, True, True), pal["crimson"], smooth=True))
    deck_objs.append(make_obj("InstrumentBaySmooth", bm_loft_rings(bay_rings, True, True), pal["dash"], smooth=True))

    # --------------------------------------------------------------------------------------------
    # E. LEFT (`-X = -0.55`) ATTON PILOT STATION: PORT THROTTLE QUADRANT, OT CRT, 3D RADAR & SYSTEM MAP!
    # --------------------------------------------------------------------------------------------
    # 1. PORT SIDE THROTTLE QUADRANT (`THROTTLE_BASE = (-0.98, -0.445, -0.66)`, pitch `-0.14`)
    #    Sloped brushed-metal side console cleanly meeting port wall — right under Atton's palm-down left hand!
    ped_rot = (-0.14, 0.0, 0.0)
    add_box_e(deck_objs, "PortThrottlePod", (-1.04, -0.59, -0.64), (0.17, 0.16, 0.36), ped_rot, pal["dash"], bevel_w=0.010)
    add_box_e(deck_objs, "PortThrottleGuardL", (-1.18, -0.44, -0.64), (0.022, 0.028, 0.34), ped_rot, pal["strut"], bevel_w=0.005)
    add_box_e(deck_objs, "PortThrottlePlate", (THROTTLE_BASE[0], THROTTLE_BASE[1], THROTTLE_BASE[2]), (0.078, 0.016, 0.22), ped_rot, pal["chrome"], bevel_w=0.004)
    add_box_e(deck_objs, "PortThrottleSlot", (THROTTLE_BASE[0], THROTTLE_BASE[1] + 0.009, THROTTLE_BASE[2]), (0.016, 0.010, 0.178), ped_rot, pal["rubber"], bevel_w=0.002)
    # Graduated chrome detent ticks & backlit throttle bar along port throttle gate
    for ti in range(6):
        tz = THROTTLE_BASE[2] - 0.080 + ti * 0.032
        add_box_e(deck_objs, f"ThrTick_{ti}", (THROTTLE_BASE[0] - 0.044, THROTTLE_BASE[1] + 0.014, tz), (0.016, 0.004, 0.004), ped_rot, pal["strut"], bevel_w=0.001)
    # Port sidewall tactical toggle switches & braided power hoses beside Atton's left elbow!
    for si in range(5):
        sz = -0.82 + si * 0.068
        add_cyl_e(deck_objs, f"PortSideSw_{si}", (-1.16, -0.42, sz), (-1.12, -0.39, sz), 0.005, 0.0035, segs=8, mat=pal["chrome"])
        ec = [em_amber, em_cyan, em_green, em_amber, em_red][si]
        add_box_e(extra_objs, f"PortSideLed_{si}", (-1.14, -0.428, sz), (0.010, 0.005, 0.014), ped_rot, ec, bevel_w=0.0)
    # Braided cable snaking out of port throttle housing down to cabin deck
    deck_objs.append(make_obj("PortThrCable", bm_tube_path([
        e2b(-1.14, -0.58, -0.34), e2b(-1.20, -0.74, -0.26), e2b(-1.22, -0.88, -0.18),
    ], 0.016, 10), pal["rubber"]))

    # 2. Left-of-Pilot Recessed OT Targeting Computer CRT (`CRT_CENTER = (-0.92, -0.366, -0.960)`)
    crt_rot = (-0.32, 0.24, 0.0)
    crt_rm = rot_e_mat3(crt_rot)
    crt_fwd = crt_rm @ Vector((0.0, 0.0, 1.0))
    crt_up = crt_rm @ Vector((0.0, 1.0, 0.0))
    crt_right = crt_rm @ Vector((1.0, 0.0, 0.0))
    crt_c = Vector(CRT_CENTER)
    def crt_l2e(lx, ly, lz):
        p = crt_c + crt_right * lx + crt_up * ly + crt_fwd * lz
        return (p.x, p.y, p.z)
    # Recessed chassis strictly BEHIND CRT glass face (`lz = -0.042`), glossy dark CRT screen cleanly PROUD at `lz = +0.002`!
    add_box_e(deck_objs, "CrtChassis", crt_l2e(0.0, 0.0, -0.042), (0.144, 0.104, 0.040), crt_rot, pal["strut"], bevel_w=0.007)
    add_box_e(deck_objs, "CrtWell", crt_l2e(0.0, 0.0, 0.001), (0.124, 0.084, 0.004), crt_rot, pal["crt_well"], bevel_w=0.001)
    # Subtle glowing OT amber CRT corner bezel tick lines (leaves center 100% dark & clear for live 3D targeting wireframe!)
    add_box_e(extra_objs, "CrtRimTop", crt_l2e(0.0,  0.074, 0.006), (0.112, 0.0025, 0.002), crt_rot, em_amber, bevel_w=0.0)
    add_box_e(extra_objs, "CrtRimBot", crt_l2e(0.0, -0.074, 0.006), (0.112, 0.0025, 0.002), crt_rot, em_amber, bevel_w=0.0)
    add_box_e(deck_objs, "CrtHoodTop", crt_l2e(0.0, 0.100, 0.022), (0.144, 0.011, 0.048), crt_rot, pal["strut"], bevel_w=0.004)
    for sgn in (-1.0, 1.0):
        add_box_e(deck_objs, f"CrtHoodSide_{sgn:+.0f}", crt_l2e(sgn * 0.134, 0.0, 0.018), (0.011, 0.096, 0.044), crt_rot, pal["strut"], bevel_w=0.004)
    for di, dx in enumerate((-0.072, 0.0, 0.072)):
        p0 = crt_l2e(dx, -0.104, 0.002)
        p1 = crt_l2e(dx, -0.104, 0.028)
        add_cyl_e(deck_objs, f"CrtKnob_{di}", p0, p1, 0.014, 0.012, segs=14, mat=pal["brass" if di == 1 else "chrome"])

    # 3. Center-of-Pilot Corellian Brass 3D X-Y-Z Radar Emitter Dish (`x = -0.55, y = -0.382, z = -0.908`)
    add_cyl_e(deck_objs, "RadarPedBase", (PILOT_X, -0.465, -0.920), (PILOT_X, -0.398, -0.910), 0.156, 0.142, segs=32, mat=pal["strut"])
    add_cyl_e(deck_objs, "RadarBrassRing", (PILOT_X, -0.400, -0.910), (PILOT_X, -0.378, -0.905), 0.146, 0.136, segs=32, mat=pal["brass"])
    add_cyl_e(deck_objs, "RadarEmitterLens", (PILOT_X, -0.386, -0.908), (PILOT_X, -0.374, -0.904), 0.118, 0.112, segs=28, mat=pal["crt_well"])
    for fi in range(8):
        fa = 2.0 * math.pi * fi / 8.0 + math.pi / 8.0
        fx = PILOT_X + math.cos(fa) * 0.140
        fz = -0.908 + math.sin(fa) * 0.140
        add_box_e(deck_objs, f"RadarFin_{fi}", (fx, -0.380, fz), (0.012, 0.015, 0.022), (0.0, -fa, 0.0), pal["chrome"], bevel_w=0.002)

    # 4. Center-Right 3D Planet & Moon(s) System Map Astrogation Projector (`SYSMAP_EMITTER = (-0.11, -0.364, -0.835)`)
    sx, sz = SYSMAP_EMITTER[0], SYSMAP_EMITTER[2]
    add_cyl_e(deck_objs, "SysMapPedBase", (sx, -0.475, sz - 0.02), (sx, -0.392, sz), 0.138, 0.122, segs=28, mat=pal["strut"])
    add_cyl_e(deck_objs, "SysMapBrassCollar", (sx, -0.395, sz), (sx, -0.372, sz + 0.004), 0.126, 0.114, segs=28, mat=pal["brass"])
    add_cyl_e(deck_objs, "SysMapLensCore", (sx, -0.376, sz + 0.002), (sx, -0.364, sz + 0.005), 0.092, 0.086, segs=24, mat=pal["crt_well"])
    for ci in range(4):
        ca = math.radians(45.0 + ci * 90.0)
        p0 = (sx + math.cos(ca) * 0.118, -0.378, sz + math.sin(ca) * 0.118)
        p1 = (sx + math.cos(ca) * 0.100, -0.336, sz + math.sin(ca) * 0.100)
        add_cyl_e(deck_objs, f"SysClaw_{ci}", p0, p1, 0.011, 0.006, segs=10, mat=pal["brass"])

    # 5. Pilot Steering Column Recess Housing (`x = -0.55, y = -0.535, z = -0.84`) + Low Unobtrusive Pilot Cushion
    add_cyl_e(deck_objs, "YokeBoot", (PILOT_X, -0.55, -0.96), (PILOT_X, -0.525, -0.78), 0.072, 0.058, segs=16, mat=pal["rubber"])
    add_cyl_e(deck_objs, "YokeCollar", (PILOT_X, -0.53, -0.80), (PILOT_X, -0.522, -0.76), 0.064, 0.062, segs=16, mat=pal["chrome"])
    # Low hidden thigh bolster below Atton's eye (backrest/headrest omitted so camera NEVER clips!)
    add_box_e(cabin_objs, "PilotLowBase", (PILOT_X, -0.78, 0.06), (0.24, 0.05, 0.22), (0, 0, 0), pal["pad_dark"], bevel_w=0.012)

    # --------------------------------------------------------------------------------------------
    # F. SHARED CENTER CONSOLE PEDESTAL (`CX = 0.00`) — TWIN CHROME HYPERDRIVE SLOTS & BRAIDED CABLES
    # --------------------------------------------------------------------------------------------
    add_box_e(deck_objs, "CenterPedestal", (CX, -0.66, -0.62), (0.21, 0.22, 0.44), ped_rot, pal["dash"], bevel_w=0.012)
    for sgn in (-1.0, 1.0):
        add_box_e(deck_objs, f"CenterPedRail_{sgn:+.0f}", (CX + sgn * 0.20, -0.48, -0.62), (0.018, 0.030, 0.42), ped_rot, pal["strut"], bevel_w=0.005)
    # Recessed twin Corellian hyperdrive lever track plate dead-center at `x = 0.00`!
    add_box_e(deck_objs, "HyperPlate", (HYPERDRIVE_BASE[0], HYPERDRIVE_BASE[1], HYPERDRIVE_BASE[2]), (0.095, 0.016, 0.19), ped_rot, pal["chrome"], bevel_w=0.004)
    for hx in (-0.032, 0.032):
        add_box_e(deck_objs, f"HyperSlot_{hx:+.3f}", (hx, HYPERDRIVE_BASE[1] + 0.009, HYPERDRIVE_BASE[2]), (0.010, 0.010, 0.150), ped_rot, pal["rubber"], bevel_w=0.001)
    # Backlit tactile power-distribution keypad rows sitting 100% PROUD on the sloped center pedestal top!
    ped_rm = rot_e_mat3(ped_rot)
    ped_origin = Vector((CX, -0.66, -0.62))
    for r in range(3):
        for c in range(4):
            lx = -0.105 + c * 0.070
            lz = 0.26 - r * 0.064
            p_base = ped_origin + ped_rm @ Vector((lx, 0.224, lz))
            p_glow = ped_origin + ped_rm @ Vector((lx, 0.236, lz))
            add_box_e(deck_objs, f"PedKey_{r}_{c}", (p_base.x, p_base.y, p_base.z), (0.022, 0.009, 0.018), ped_rot, pal["chrome"], bevel_w=0.002)
            ec = [em_cyan, em_amber, em_ivory, em_green][(r * 4 + c) % 4]
            add_box_e(extra_objs, f"PedKeyEm_{r}_{c}", (p_glow.x, p_glow.y, p_glow.z), (0.015, 0.003, 0.012), ped_rot, ec, bevel_w=0.0)
    # Heavy braided cables looping cleanly from center pedestal aft edge down into the scuffed walkway trough!
    for ci, (cx_off, rad) in enumerate(((-0.14, 0.016), (-0.10, 0.012), (0.14, 0.016))):
        deck_objs.append(make_obj(f"CenterCable_{ci}", bm_tube_path([
            e2b(cx_off, -0.58, -0.22), e2b(cx_off * 1.15, -0.76, -0.14), e2b(cx_off * 1.25, -0.87, 0.04),
        ], rad, 10), pal["rubber"]))

    # --------------------------------------------------------------------------------------------
    # G. RIGHT (`+X = +0.55`) CO-PILOT STATION: SCULPTED LEATHER SEAT + SLOPED NAVICOMPUTER / SHIELD CONSOLE!
    # --------------------------------------------------------------------------------------------
    SX = COPILOT_X
    SZ = 0.04
    # 1. Museum-Grade Sculpted Corellian Saddle-Leather Co-Pilot Bucket Seat (`x = +0.55`)!
    add_cyl_e(cabin_objs, "CoSeatPedestal", (SX, -0.92, SZ + 0.04), (SX, -0.60, SZ + 0.04), 0.11, 0.085, segs=18, mat=pal["strut"])
    add_cyl_e(cabin_objs, "CoSeatBaseFlange", (SX, -0.92, SZ + 0.04), (SX, -0.87, SZ + 0.04), 0.22, 0.18, segs=18, mat=pal["chrome"])
    add_box_e(cabin_objs, "CoSeatPanShell", (SX, -0.58, SZ - 0.02), (0.26, 0.040, 0.25), (0.08, 0, 0), pal["strut"], bevel_w=0.012)
    add_box_e(cabin_objs, "CoSeatBackShell", (SX, -0.22, SZ + 0.27), (0.25, 0.34, 0.042), (-0.18, 0, 0), pal["strut"], bevel_w=0.014)
    # Ribbed quilted saddle-leather seat cushions + thigh bolsters
    for bi in range(4):
        bz = SZ - 0.20 + bi * 0.105
        add_box_e(cabin_objs, f"CoPanCush_{bi}", (SX, -0.535 + bi * 0.007, bz), (0.20, 0.036, 0.046), (0.08, 0, 0), pal["leather"], bevel_w=0.014)
    for sgn in (-1.0, 1.0):
        add_box_e(cabin_objs, f"CoThighBol_{sgn:+.0f}", (SX + sgn * 0.225, -0.50, SZ - 0.02), (0.055, 0.060, 0.23), (0.08, 0, -sgn * 0.20), pal["leather"], bevel_w=0.016)
    # 5 plush quilted horizontal backrest ribs + torso wrap wings
    for bi in range(5):
        by = -0.42 + bi * 0.102
        bz = SZ + 0.195 + bi * 0.018
        add_box_e(cabin_objs, f"CoBackCush_{bi}", (SX, by, bz), (0.195, 0.044, 0.045), (-0.18, 0, 0), pal["leather"], bevel_w=0.015)
    for sgn in (-1.0, 1.0):
        add_box_e(cabin_objs, f"CoSideWrap_{sgn:+.0f}", (SX + sgn * 0.225, -0.22, SZ + 0.21), (0.052, 0.28, 0.075), (-0.18, sgn * 0.26, 0), pal["leather"], bevel_w=0.016)
    # Twin chrome headrest posts + iconic Corellian winged padded headrest
    for sgn in (-1.0, 1.0):
        add_cyl_e(cabin_objs, f"CoHeadPost_{sgn:+.0f}", (SX + sgn * 0.085, 0.04, SZ + 0.28), (SX + sgn * 0.085, 0.15, SZ + 0.29), 0.014, 0.014, segs=10, mat=pal["chrome"])
    add_box_e(cabin_objs, "CoHeadrestCore", (SX, 0.20, SZ + 0.265), (0.145, 0.085, 0.058), (-0.08, 0, 0), pal["pad_dark"], bevel_w=0.020)
    for sgn in (-1.0, 1.0):
        add_box_e(cabin_objs, f"CoHeadWing_{sgn:+.0f}", (SX + sgn * 0.16, 0.20, SZ + 0.235), (0.042, 0.078, 0.056), (-0.08, sgn * 0.42, 0), pal["leather"], bevel_w=0.015)
    # Folding padded leather armrests + chrome hinges + shoulder harness webbing & buckles!
    for sgn in (-1.0, 1.0):
        add_box_e(cabin_objs, f"CoArmRest_{sgn:+.0f}", (SX + sgn * 0.285, -0.34, SZ - 0.02), (0.044, 0.036, 0.22), (0.0, 0, 0), pal["leather"], bevel_w=0.012)
        add_cyl_e(cabin_objs, f"CoArmPivot_{sgn:+.0f}", (SX + sgn * 0.24, -0.34, SZ + 0.18), (SX + sgn * 0.30, -0.34, SZ + 0.18), 0.022, 0.022, segs=10, mat=pal["chrome"])
        add_box_e(cabin_objs, f"CoHarness_{sgn:+.0f}", (SX + sgn * 0.115, -0.14, SZ + 0.175), (0.024, 0.22, 0.008), (-0.18, 0, sgn * 0.06), pal["rubber"], bevel_w=0.002)
        add_box_e(cabin_objs, f"CoBuckle_{sgn:+.0f}", (SX + sgn * 0.115, -0.26, SZ + 0.155), (0.028, 0.024, 0.010), (-0.18, 0, 0), pal["chrome"], bevel_w=0.002)

    # 2. Right Co-Pilot Dual-Grip Flight Yoke (`x = +0.55, z = -0.65`)
    add_cyl_e(cabin_objs, "CoYokeShaft", (SX, -0.54, -0.96), (SX, -0.48, -0.68), 0.034, 0.026, segs=12, mat=pal["strut"])
    add_box_e(cabin_objs, "CoYokeBar", (SX, -0.46, -0.65), (0.14, 0.018, 0.020), (0, 0, 0), pal["strut"], bevel_w=0.005)
    for sgn in (-1.0, 1.0):
        add_cyl_e(cabin_objs, f"CoYokeGrip_{sgn:+.0f}", (SX + sgn * 0.135, -0.49, -0.64), (SX + sgn * 0.145, -0.37, -0.64), 0.018, 0.016, segs=12, mat=pal["rubber"])
    add_cyl_e(cabin_objs, "CoYokeHub", (SX, -0.455, -0.66), (SX, -0.455, -0.625), 0.032, 0.028, segs=14, mat=pal["crimson"])

    # 3. Right Co-Pilot Sloped Navicomputer & Deflector Shield Console with GLOWING CYAN HOLO-GRID!
    def add_copilot_mfd(tag, center_e, half_wh, rot_e, style=0):
        w, h = half_wh
        rm = rot_e_mat3(rot_e)
        fwd, up, right = rm @ Vector((0, 0, 1)), rm @ Vector((0, 1, 0)), rm @ Vector((1, 0, 0))
        c0 = Vector(center_e)
        def l2e(lx, ly, lz):
            p = c0 + right * lx + up * ly + fwd * lz
            return (p.x, p.y, p.z)
        add_box_e(cabin_objs, f"{tag}_Frame", center_e, (w + 0.026, h + 0.026, 0.028), rot_e, pal["strut"], bevel_w=0.006)
        add_box_e(cabin_objs, f"{tag}_Hood", l2e(0.0, h + 0.022, 0.036), (w + 0.026, 0.010, 0.036), rot_e, pal["dash"], bevel_w=0.003)
        add_box_e(cabin_objs, f"{tag}_Well", l2e(0.0, 0.0, 0.026), (w, h, 0.004), rot_e, pal["crt_well"], bevel_w=0.0)
        # Subtle glowing cyan holo-panel background + razor-crisp Star Wars nav-grid & deflector shield bars!
        add_box_e(extra_objs, f"{tag}_Bg", l2e(0.0, 0.0, 0.030), (w * 0.94, h * 0.90, 0.002), rot_e, em_cyan_dim, bevel_w=0.0)
        if style == 0:
            # Glowing cyan navicomputer coordinate grid + hyperspace vector lines!
            for gi in (-2, -1, 0, 1, 2):
                add_box_e(extra_objs, f"{tag}_GridH_{gi}", l2e(0.0, gi * h * 0.34, 0.033), (w * 0.88, 0.0032, 0.002), rot_e, em_cyan, bevel_w=0.0)
                add_box_e(extra_objs, f"{tag}_GridV_{gi}", l2e(gi * w * 0.36, 0.0, 0.033), (0.0032, h * 0.82, 0.002), rot_e, em_cyan, bevel_w=0.0)
            # Hyperspace waypoint amber nodes!
            for ni, (nx, ny) in enumerate(((-0.42, 0.28), (0.14, -0.10), (0.52, 0.36))):
                add_box_e(extra_objs, f"{tag}_Node_{ni}", l2e(nx * w, ny * h, 0.035), (0.010, 0.010, 0.002), rot_e, em_amber, bevel_w=0.0)
        else:
            # Deflector shield quadrant bars + reactor power columns!
            for bi in range(5):
                bx = -w * 0.66 + bi * (w * 0.16)
                bh = h * (0.25 + 0.12 * ((bi * 2 + 1) % 4))
                ec = em_cyan if bi < 3 else (em_green if bi == 3 else em_amber)
                add_box_e(extra_objs, f"{tag}_Bar_{bi}", l2e(bx, -h * 0.62 + bh, 0.034), (w * 0.048, bh, 0.002), rot_e, ec, bevel_w=0.0)
            # Shield status wireframe diamond on right side of display
            add_box_e(extra_objs, f"{tag}_ShH", l2e(w * 0.42, 0.0, 0.034), (w * 0.32, 0.004, 0.002), rot_e, em_cyan, bevel_w=0.0)
            add_box_e(extra_objs, f"{tag}_ShV", l2e(w * 0.42, 0.0, 0.034), (0.004, h * 0.56, 0.002), rot_e, em_cyan, bevel_w=0.0)
            add_box_e(extra_objs, f"{tag}_ShCore", l2e(w * 0.42, 0.0, 0.035), (0.014, 0.018, 0.002), rot_e, em_green, bevel_w=0.0)

    # Sloped co-pilot twin navicomputer/shield displays (`x = +0.44` & `x = +0.90`, angled slightly toward cabin!)
    add_copilot_mfd("CoNavMfd", (0.44, -0.376, -1.035), (0.165, 0.095), (-0.34, -0.14, 0.0), style=0)
    add_copilot_mfd("CoShieldMfd", (0.88, -0.376, -0.960), (0.155, 0.090), (-0.34, -0.28, 0.0), style=1)
    # Physical chrome toggle switch row & brass rotary knobs beneath co-pilot navicomputer!
    for ki in range(5):
        kx = 0.34 + ki * 0.145
        add_cyl_e(cabin_objs, f"CoDial_{ki}", (kx, -0.468, -0.90), (kx, -0.456, -0.872), 0.013, 0.011, segs=12, mat=pal["brass" if ki % 2 == 0 else "chrome"])

    # Starboard sidewall breaker & shield systems bank beside co-pilot's right arm!
    add_box_e(cabin_objs, "StbdSidePanel", (1.16, -0.43, -0.52), (0.095, 0.042, 0.28), (-0.12, -0.16, 0.52), pal["dash"], bevel_w=0.006)
    for si in range(6):
        sz = -0.68 + si * 0.062
        add_cyl_e(cabin_objs, f"StbdSw_{si}", (1.14, -0.40, sz), (1.10, -0.372, sz), 0.005, 0.0035, segs=8, mat=pal["chrome"])
        ec = [em_cyan, em_cyan, em_green, em_amber, em_amber, em_red][si]
        add_box_e(extra_objs, f"StbdSwEm_{si}", (1.11, -0.412, sz), (0.008, 0.005, 0.012), (0, 0, 0.52), ec, bevel_w=0.0)
    # Braided cables snaking neatly under starboard co-pilot console
    cabin_objs.append(make_obj("StbdConsoleCable", bm_tube_path([
        e2b(1.14, -0.54, -0.30), e2b(1.22, -0.72, -0.22), e2b(1.24, -0.88, -0.10),
    ], 0.016, 10), pal["rubber"]))

    # --------------------------------------------------------------------------------------------
    # H. SYMMETRIC EXTERIOR *EBON HAWK* FORWARD BOW MANDIBLES & HEAVY LASER CANNONS (`CX = 0.00`)
    # --------------------------------------------------------------------------------------------
    for sgn, tag in ((-1.0, "Port"), (1.0, "Stbd")):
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
        ext_objs.append(make_obj(f"ExtMandible_{tag}", bm_loft_rings([r_root, r_mid, r_tip], True, True), pal["ext_hull"], bevel_w=0.025))
        # Iconic weathered crimson-rust Corellian armor accent plates on top of each bow mandible!
        add_box_e(ext_objs, f"ExtRedStripe_{tag}", (CX + sgn * 0.86, -0.565, -3.55), (0.28, 0.024, 1.38), (0.015, -sgn * 0.08, 0), pal["crimson"], bevel_w=0.008)
        for gi in range(3):
            add_box_e(ext_objs, f"ExtVent_{tag}_{gi}", (CX + sgn * 0.68, -0.575, -2.55 - gi * 0.42), (0.16, 0.022, 0.10), (0, 0, 0), pal["strut"], bevel_w=0.004)
        # Heavy laser cannon barrel shroud (exact tips at `±0.82, -0.66, -6.85`!)
        add_cyl_e(ext_objs, f"ExtCannonBase_{tag}", (CX + sgn * 0.96, -0.66, -3.10), (CX + sgn * 0.84, -0.66, -5.65), 0.095, 0.068, segs=14, mat=pal["strut"])
        add_cyl_e(ext_objs, f"ExtCannonBarrel_{tag}", (CX + sgn * 0.84, -0.66, -5.55), (CX + sgn * 0.82, -0.66, -6.85), 0.042, 0.028, segs=12, mat=pal["chrome"])
        # Wide outboard Dynamic-class saucer hull wing shoulders visible through side windows!
        add_box_e(ext_objs, f"ExtSaucerWing_{tag}", (CX + sgn * 2.55, -0.78, -2.40), (1.35, 0.16, 1.65), (0.0, sgn * 0.24, -sgn * 0.05), pal["ext_hull"], bevel_w=0.030)
        add_box_e(ext_objs, f"ExtWingRed_{tag}", (CX + sgn * 2.35, -0.61, -2.55), (0.58, 0.022, 0.95), (0.0, sgn * 0.24, -sgn * 0.05), pal["crimson"], bevel_w=0.008)
        nav_em = em_red if sgn < 0.0 else em_green
        nav_bm = bm_ellipsoid(e2b(CX + sgn * 0.80, -0.62, -6.45), (0.032, 0.032, 0.024), 12, 8)
        extra_objs.append(make_obj(f"ExtNav_{tag}", nav_bm, nav_em, smooth=True))

    # Group emissives cleanly by material and bake all 3 dedicated 2048px PBR atlases!
    grouped_em = group_emissive_objects(extra_objs)
    hero_deck = bake_zone_mesh("EbonHawk_FlightDeck", deck_objs, grouped_em, res=res)
    hero_cabin = bake_zone_mesh("EbonHawk_CabinAndCoPilot", cabin_objs, grouped_em, res=res)
    hero_ext = bake_zone_mesh("EbonHawk_ExteriorBow", ext_objs, grouped_em, res=res)

    export_objs = [hero_deck, hero_cabin, hero_ext] + grouped_em
    bpy.ops.object.select_all(action="DESELECT")
    for o in export_objs:
        o.select_set(True)
    os.makedirs(os.path.dirname(out_path), exist_ok=True)
    bpy.ops.export_scene.gltf(
        filepath=out_path,
        export_format="GLB",
        export_yup=True,
        export_apply=True,
        export_normals=True,
        export_tangents=False,
        export_materials="EXPORT",
        export_image_format="AUTO",
        use_selection=True,
    )
    tri_total = sum(len(o.data.polygons) for o in export_objs if o.type == "MESH")
    print(f"[EXPORTED] {out_path} ({tri_total} polys, {os.path.getsize(out_path) // 1024} KB)")


# ================================================================================================
# 5. ASSET 2: CORELLIAN V-SWEPT DUAL-GRIP FLIGHT YOKE (`ebon_hawk_yoke.glb`)
# ================================================================================================

def build_ebon_hawk_yoke(out_path, res=2048):
    """Yoke origin `(0, 0, 0)` = steering pivot; grips at local `(±0.145, +0.115, +0.055)`."""
    reset_scene()
    pal = make_cockpit_palette()
    hull_objs, extra_objs = [], []
    em_red = make_emissive_material("Emissive_YokeFireRed", (1.0, 0.18, 0.12), 2.2)
    em_amber = make_emissive_material("Emissive_YokeMslAmber", (1.0, 0.62, 0.14), 2.2)
    em_cyan = make_emissive_material("Emissive_YokeBoostCyan", (0.18, 0.88, 1.0), 2.0)

    add_cyl_e(hull_objs, "YokeShaft", (0.0, 0.0, -0.18), (0.0, 0.032, 0.056), 0.026, 0.024, segs=20, mat=pal["chrome"])
    add_cyl_e(hull_objs, "YokeHubBack", (0.0, 0.036, 0.025), (0.0, 0.036, 0.072), 0.046, 0.042, segs=24, mat=pal["strut"])
    add_cyl_e(hull_objs, "YokeHubCrimson", (0.0, 0.036, 0.068), (0.0, 0.036, 0.080), 0.036, 0.034, segs=24, mat=pal["crimson"])
    add_cyl_e(hull_objs, "YokeHubBrass", (0.0, 0.036, 0.078), (0.0, 0.036, 0.086), 0.022, 0.018, segs=20, mat=pal["brass"])
    add_box_e(extra_objs, "YokeBoostLed", (0.0, 0.076, 0.068), (0.024, 0.004, 0.005), (0, 0, 0), em_cyan, bevel_w=0.0)

    for sgn, tag in ((-1.0, "L"), (1.0, "R")):
        add_box_e(hull_objs, f"YokeArm_{tag}", (sgn * 0.076, 0.054, 0.056), (0.074, 0.016, 0.018), (0, 0, sgn * 0.24), pal["strut"], bevel_w=0.005)
        add_box_e(hull_objs, f"YokeArmFlange_{tag}", (sgn * 0.076, 0.068, 0.060), (0.064, 0.005, 0.012), (0, 0, sgn * 0.24), pal["chrome"], bevel_w=0.002)
        g_bot = (sgn * 0.136, 0.050, 0.055)
        g_top = (sgn * 0.152, 0.178, 0.055)
        add_cyl_e(hull_objs, f"YokeGrip_{tag}", g_bot, g_top, 0.019, 0.0175, segs=20, mat=pal["leather"])
        # Stitched leather grip ribs along each yoke handle
        for ri in range(4):
            t = 0.22 + ri * 0.18
            p0 = Vector(g_bot).lerp(Vector(g_top), t - 0.03)
            p1 = Vector(g_bot).lerp(Vector(g_top), t + 0.03)
            add_cyl_e(hull_objs, f"YokeRib_{tag}_{ri}", p0, p1, 0.0202, 0.0202, segs=18, mat=pal["rubber"])
        add_cyl_e(hull_objs, f"YokeColBot_{tag}", (sgn * 0.134, 0.038, 0.055), (sgn * 0.137, 0.058, 0.055), 0.023, 0.021, segs=18, mat=pal["chrome"])
        add_cyl_e(hull_objs, f"YokeColTop_{tag}", (sgn * 0.151, 0.172, 0.055), (sgn * 0.154, 0.190, 0.055), 0.021, 0.023, segs=18, mat=pal["chrome"])
        add_box_e(hull_objs, f"YokeThumbPod_{tag}", (sgn * 0.136, 0.184, 0.064), (0.016, 0.014, 0.014), (0, 0, -sgn * 0.15), pal["dash"], bevel_w=0.003)
        em_b = bm_ellipsoid(e2b(sgn * 0.132, 0.188, 0.076), (0.007, 0.005, 0.007), 10, 8)
        extra_objs.append(make_obj(f"YokeTrig_{tag}", em_b, em_red if sgn > 0 else em_amber, smooth=True))
        add_box_e(hull_objs, f"YokeIdxTrig_{tag}", (sgn * 0.146, 0.142, 0.032), (0.007, 0.018, 0.010), (0.28, 0, 0), pal["brass"], bevel_w=0.002)

    grouped_em = group_emissive_objects(extra_objs)
    hero = bake_zone_mesh("ebon_hawk_yoke_hull", hull_objs, grouped_em, res=res)
    bpy.ops.object.select_all(action="DESELECT")
    for o in [hero] + grouped_em:
        o.select_set(True)
    bpy.ops.export_scene.gltf(
        filepath=out_path,
        export_format="GLB",
        export_yup=True,
        export_apply=True,
        export_normals=True,
        export_tangents=False,
        export_materials="EXPORT",
        export_image_format="AUTO",
        use_selection=True,
    )
    print(f"[EXPORTED] {out_path} ({os.path.getsize(out_path) // 1024} KB)")


# ================================================================================================
# 6. ASSETS 3 & 4: PHOTOREAL ATTON RAND HANDS, OXBLOOD FINGERLESS GAUNTLETS & LINEN SLEEVES
# ================================================================================================

def bm_tapered_tube(pts, radii, segs=16, cap=True):
    rings = []
    t0 = (Vector(pts[1]) - Vector(pts[0])).normalized()
    ref = Vector((0, 0, 1)) if abs(t0.z) < 0.88 else Vector((1, 0, 0))
    u = t0.cross(ref).normalized()
    v = t0.cross(u).normalized()
    for i, p in enumerate(pts):
        p = Vector(p)
        if i == 0:
            t = t0
        elif i == len(pts) - 1:
            t = (p - Vector(pts[-2])).normalized()
        else:
            t = (Vector(pts[i + 1]) - Vector(pts[i - 1])).normalized()
        u = u - t * u.dot(t)
        if u.length_squared < 1e-6:
            ref2 = Vector((0, 0, 1)) if abs(t.z) < 0.88 else Vector((1, 0, 0))
            u = t.cross(ref2).normalized()
        else:
            u.normalize()
        v = t.cross(u).normalized()
        r_item = radii[i]
        rx, ry = r_item if isinstance(r_item, tuple) else (r_item, r_item)
        ring = []
        for k in range(segs):
            a = 2.0 * math.pi * k / segs
            ring.append(p + u * (math.cos(a) * rx) + v * (math.sin(a) * ry))
        rings.append(ring)
    return bm_loft_rings(rings, cap_start=cap, cap_end=cap)


def build_pilot_arm(side, out_path, res=2048):
    """
    Photoreal 2048px Cycles-baked Atton Rand (`p_attonbb`) hands & forearms:
      * Bare sculpted human fingers + thumb with natural fingernails
      * Fitted oxblood-burgundy fingerless suede leather gauntlets with rolled cuffs & brass wrist strap buckle!
      * Organically pleated billowy off-white woven linen smuggler sleeves tucked cleanly into gauntlet cuff!
    Origin `(0, 0, 0)` in Engine space = exact grip-center inside the curled palm.
    `side`: +1.0 = Right arm (back of hand +X, thumb +Y), -1.0 = Left arm (back of hand -X, thumb +Y).
    """
    reset_scene()
    pal = make_cockpit_palette()
    hull_objs = []
    s = float(side)
    tag = "R" if s > 0 else "L"

    # 1. Bare Human Hand Core + 4 Seamless Curled Fingers + Fingernails
    knuck_bridge = bm_ellipsoid(e2b(s * 0.020, 0.001, 0.012), (0.013, 0.018, 0.038), 18, 12)
    hull_objs.append(make_obj(f"AttonKnuckleBridge_{tag}", knuck_bridge, pal["atton_skin"], smooth=True))

    finger_specs = [
        ("Idx",  0.029,  0.0098, -0.0290,  0.0012),
        ("Mid",  0.010,  0.0102, -0.0310,  0.0000),
        ("Rng", -0.0095, 0.0096, -0.0295, -0.0008),
        ("Pnk", -0.0275, 0.0086, -0.0260, -0.0016),
    ]
    for fname, fy, fr, z_front, y_splay in finger_specs:
        pts_e = [
            (s * 0.022, fy,                0.016),
            (s * 0.026, fy + y_splay * 0.3, 0.002),
            (s * 0.025, fy + y_splay * 0.5,-0.014),
            (s * 0.014, fy + y_splay * 0.8, z_front),
            (-s * 0.008, fy + y_splay,      z_front + 0.003),
            (-s * 0.021, fy + y_splay,     -0.006),
        ]
        pts_b = [e2b(*p) for p in pts_e]
        rads = [fr * 1.08, fr * 1.05, fr * 0.99, fr * 1.01, fr * 0.90, fr * 0.72]
        hull_objs.append(make_obj(f"AttonFinger_{tag}_{fname}", bm_tapered_tube(pts_b, rads, segs=16), pal["atton_skin"], smooth=True))
        nail_c = e2b(-s * 0.015, fy + y_splay, z_front + 0.0052)
        hull_objs.append(make_obj(f"AttonNail_{tag}_{fname}", bm_ellipsoid(nail_c, (fr * 0.38, fr * 0.64, fr * 0.54), 10, 6), pal["atton_nail"], smooth=True))

    thumb_pts = [
        e2b(s * 0.016, 0.014,  0.036),
        e2b(s * 0.011, 0.026,  0.029),
        e2b(s * 0.001, 0.039,  0.021),
        e2b(-s * 0.009, 0.049, 0.009),
        e2b(-s * 0.015, 0.053,-0.004),
    ]
    hull_objs.append(make_obj(f"AttonThumb_{tag}", bm_tapered_tube(thumb_pts, [0.0160, 0.0142, 0.0116, 0.0102, 0.0082], segs=16), pal["atton_skin"], smooth=True))
    hull_objs.append(make_obj(f"AttonThumbNail_{tag}", bm_ellipsoid(e2b(-s * 0.011, 0.0568, -0.002), (0.0056, 0.0066, 0.0034), 8, 6), pal["atton_nail"], smooth=True))

    # 2. Canonical Oxblood Suede Fingerless Gauntlet + Rolled Hem Trim + Stitched Wrist Strap & Brass Buckle!
    gauntlet_stations = [
        ((s * 0.020, -0.001, 0.012), 0.020, 0.041),
        ((s * 0.021, -0.002, 0.028), 0.022, 0.044),
        ((s * 0.021, -0.003, 0.048), 0.024, 0.041),
        ((s * 0.020, -0.005, 0.072), 0.027, 0.035),
        ((s * 0.020, -0.006, 0.105), 0.032, 0.037),
        ((s * 0.020, -0.007, 0.142), 0.038, 0.042),
        ((s * 0.021, -0.008, 0.184), 0.044, 0.047),
        ((s * 0.022, -0.008, 0.214), 0.048, 0.051),
        ((s * 0.022, -0.008, 0.230), 0.050, 0.053),
    ]
    g_rings = []
    for idx_g, ((cx, cy, cz), rx, ry) in enumerate(gauntlet_stations):
        ring = []
        fold = 1.0 + (0.028 if idx_g in (3, 5) else (-0.018 if idx_g == 4 else 0.0))
        for k in range(28):
            a = 2.0 * math.pi * k / 28.0
            ca, sa = math.cos(a), math.sin(a)
            ring.append(e2b(cx + ca * rx * fold, cy + sa * ry * fold, cz + (0.007 * max(0.0, sa) if idx_g == 0 else 0.0)))
        g_rings.append(ring)
    hull_objs.append(make_obj(f"AttonGauntlet_{tag}", bm_loft_rings(g_rings, True, True), pal["atton_gauntlet"], smooth=True))

    def add_suede_hem(name, cx, cy, cz, rx, ry, thick=0.0045, thumb_slant=0.0):
        hem_rings = []
        for dz, rmul in ((-thick, 0.985), (0.0, 1.036), (thick, 0.985)):
            ring = []
            for k in range(28):
                a = 2.0 * math.pi * k / 28.0
                ca, sa = math.cos(a), math.sin(a)
                ring.append(e2b(cx + ca * rx * rmul, cy + sa * ry * rmul, cz + dz + thumb_slant * max(0.0, sa)))
            hem_rings.append(ring)
        hull_objs.append(make_obj(name, bm_loft_rings(hem_rings, False, False), pal["atton_gauntlet_trim"], smooth=True))

    add_suede_hem(f"AttonKnuckleHem_{tag}", s * 0.020, -0.001, 0.013, 0.0204, 0.0415, thick=0.0036, thumb_slant=0.007)
    add_suede_hem(f"AttonWristStrap_{tag}", s * 0.020, -0.005, 0.082, 0.0295, 0.0365, thick=0.0090, thumb_slant=0.0)
    add_suede_hem(f"AttonCuffRim_{tag}", s * 0.022, -0.008, 0.228, 0.0502, 0.0532, thick=0.0054, thumb_slant=0.0)
    # Brushed Corellian brass gauntlet wrist buckle clasp on dorsal outer wrist!
    add_box_e(hull_objs, f"AttonBuckle_{tag}", (s * 0.051, -0.005, 0.082), (0.0045, 0.011, 0.012), (0, 0, 0), pal["brass"], bevel_w=0.0015)

    # 3. Organically Pleated Billowy Off-White Woven Linen Smuggler Shirt Sleeve (with natural forearm drape!)
    sleeve_stations = [
        ((s * 0.022, -0.008, 0.220), 0.044, 0.046, 0.032),
        ((s * 0.023, -0.009, 0.250), 0.060, 0.064, 0.085),
        ((s * 0.024, -0.013, 0.315), 0.066, 0.070, 0.075),
        ((s * 0.026, -0.018, 0.420), 0.064, 0.067, 0.060),
        ((s * 0.029, -0.020, 0.560), 0.068, 0.071, 0.045),
        ((s * 0.034, -0.024, 0.760), 0.064, 0.066, 0.025),
    ]
    s_rings = []
    for idx_s, ((cx, cy, cz), rx, ry, pleat_amp) in enumerate(sleeve_stations):
        ring = []
        for k in range(32):
            a = 2.0 * math.pi * k / 32.0
            # Natural gravity drape on underside (-sin) + soft gathered linen pleats!
            pleat = 1.0 + pleat_amp * math.sin(6.0 * a + idx_s * 0.28) + 0.025 * math.cos(3.0 * a - 0.5)
            drape_y = -0.008 * max(0.0, -math.sin(a)) * (1.0 if 1 <= idx_s <= 4 else 0.0)
            ring.append(e2b(cx + math.cos(a) * rx * pleat, cy + math.sin(a) * ry * pleat + drape_y, cz))
        s_rings.append(ring)
    hull_objs.append(make_obj(f"AttonLinenSleeve_{tag}", bm_loft_rings(s_rings, True, True), pal["atton_shirt"], smooth=True))

    hero = bake_zone_mesh(f"pilot_arm_{tag.lower()}_hull", hull_objs, [], res=res)
    bpy.ops.object.select_all(action="DESELECT")
    hero.select_set(True)
    bpy.ops.export_scene.gltf(
        filepath=out_path,
        export_format="GLB",
        export_yup=True,
        export_apply=True,
        export_normals=True,
        export_tangents=False,
        export_materials="EXPORT",
        export_image_format="AUTO",
        use_selection=True,
    )
    print(f"[EXPORTED] {out_path} ({os.path.getsize(out_path) // 1024} KB)")


# ================================================================================================
# 7. COMPOSITED PHOTOREAL CYCLES VERIFICATION RENDERS (SHOWING COMPLETE ASSEMBLED LEFT-SEAT COCKPIT!)
# ================================================================================================

def render_assembled_cockpit_views(out_dir, render_dir, width=1600, height=900, samples=48):
    """
    Imports our 4 final exported GLBs (`ebon_hawk_cockpit`, `ebon_hawk_yoke`, `pilot_arm_r`, `pilot_arm_l`),
    poses Atton's left-seat yoke & hands (one hand on yoke, left hand resting palm-down on port throttle in
    shot 1; both hands on yoke + look-right into co-pilot seat in shot 2!), lights with cinematic starlight +
    warm amber console bounce + cool cyan co-pilot glow, and renders 3 photoreal 1600x900 verification PNGs!
    """
    os.makedirs(render_dir, exist_ok=True)
    reset_scene()
    scene = bpy.context.scene

    def import_glb(fname, name_prefix):
        before = set(bpy.data.objects)
        bpy.ops.import_scene.gltf(filepath=os.path.join(out_dir, fname))
        added = [o for o in bpy.data.objects if o not in before]
        root = bpy.data.objects.new(f"{name_prefix}_Root", None)
        scene.collection.objects.link(root)
        for o in added:
            if o.parent is None:
                o.parent = root
        return root

    import_glb("ebon_hawk_cockpit.glb", "Cockpit")
    yoke_root = import_glb("ebon_hawk_yoke.glb", "Yoke")
    arm_r_root = import_glb("pilot_arm_r.glb", "ArmR")
    arm_l_root = import_glb("pilot_arm_l.glb", "ArmL")

    # Place yoke at exact left-seat pivot `YOKE_PIVOT = (-0.55, -0.535, -0.70)`
    yoke_root.location = e2b(*YOKE_PIVOT)

    # Helper matching `space_combat.rs::build_arm_local` in Engine Y-up -> Blender Z-up!
    def pose_arm_e(root_obj, hand_e, shoulder_e, up_hint_e, wrist_roll):
        hp, sp, uh = Vector(hand_e), Vector(shoulder_e), Vector(up_hint_e)
        z_ax = (sp - hp).normalized()
        x_ax = uh.cross(z_ax).normalized()
        y_ax = z_ax.cross(x_ax).normalized()
        # Local wrist roll around z_ax
        c, s = math.cos(wrist_roll), math.sin(wrist_roll)
        xr = x_ax * c + y_ax * s
        yr = -x_ax * s + y_ax * c
        # Engine arm basis columns `(xr, yr, z_ax)` mapped to Blender `(X_b = X_e, Y_b = -Z_e, Z_b = Y_e)`!
        bx = v_e2b(xr)
        by = v_e2b(-z_ax)
        bz = v_e2b(yr)
        mat = Matrix((
            (bx.x, by.x, bz.x, 0.0),
            (bx.y, by.y, bz.y, 0.0),
            (bx.z, by.z, bz.z, 0.0),
            (0.0, 0.0, 0.0, 1.0),
        ))
        root_obj.location = e2b(*hp)
        root_obj.rotation_mode = "QUATERNION"
        root_obj.rotation_quaternion = mat.to_quaternion()

    # Pose Right Hand on Right Yoke Grip & Left Hand on Left Yoke Grip (then throttle in shot 3!)
    r_grip = (YOKE_PIVOT[0] + 0.145, YOKE_PIVOT[1] + 0.115, YOKE_PIVOT[2] + 0.055)
    l_yoke_grip = (YOKE_PIVOT[0] - 0.145, YOKE_PIVOT[1] + 0.115, YOKE_PIVOT[2] + 0.055)
    l_thr_grip = (THROTTLE_BASE[0], THROTTLE_BASE[1] + 0.095, THROTTLE_BASE[2] - 0.020)

    # Also drop a physical sliding chrome throttle lever T-bar for the render preview!
    pal = make_cockpit_palette()
    t_objs = []
    add_box_e(t_objs, "PreviewThrStem", (THROTTLE_BASE[0], THROTTLE_BASE[1] + 0.052, THROTTLE_BASE[2] - 0.015), (0.010, 0.044, 0.012), (-0.28, 0, 0), pal["chrome"], bevel_w=0.002)
    add_cyl_e(t_objs, "PreviewThrBar", (THROTTLE_BASE[0] - 0.056, THROTTLE_BASE[1] + 0.094, THROTTLE_BASE[2] - 0.022), (THROTTLE_BASE[0] + 0.056, THROTTLE_BASE[1] + 0.094, THROTTLE_BASE[2] - 0.022), 0.015, 0.015, 14, pal["rubber"])
    for hx in (-0.032, 0.032):
        add_box_e(t_objs, f"PreviewHypStem_{hx:+.2f}", (hx, HYPERDRIVE_BASE[1] + 0.048, HYPERDRIVE_BASE[2] + 0.03), (0.007, 0.040, 0.009), (-0.26, 0, 0), pal["chrome"], bevel_w=0.001)
        add_box_e(t_objs, f"PreviewHypCap_{hx:+.2f}", (hx, HYPERDRIVE_BASE[1] + 0.088, HYPERDRIVE_BASE[2] + 0.024), (0.018, 0.008, 0.014), (-0.14, 0, 0), pal["chrome"], bevel_w=0.002)

    # Deep starfield space backdrop outside the panoramic Ebon Hawk canopy!
    world = bpy.data.worlds.new("EbonHawkSpaceWorld")
    scene.world = world
    world.use_nodes = True
    nt = world.node_tree
    nt.nodes.clear()
    out = nt.nodes.new("ShaderNodeOutputWorld")
    bg = nt.nodes.new("ShaderNodeBackground")
    bg.inputs["Strength"].default_value = 1.0
    nt.links.new(bg.outputs["Background"], out.inputs["Surface"])
    tc = nt.nodes.new("ShaderNodeTexCoord")
    vor = nt.nodes.new("ShaderNodeTexVoronoi")
    vor.inputs["Scale"].default_value = 280.0
    nt.links.new(tc.outputs["Generated"], vor.inputs["Vector"])
    ramp = nt.nodes.new("ShaderNodeValToRGB")
    ramp.color_ramp.elements[0].position = 0.0
    ramp.color_ramp.elements[0].color = (3.2, 3.4, 4.0, 1.0)
    ramp.color_ramp.elements[1].position = 0.060
    ramp.color_ramp.elements[1].color = (0.004, 0.008, 0.018, 1.0)
    nt.links.new(vor.outputs["Distance"], ramp.inputs["Fac"])
    nt.links.new(ramp.outputs["Color"], bg.inputs["Color"])

    # Photoreal multi-source cockpit lighting: warm amber console bounce + cool cyan co-pilot glow + sweeping starlight!
    light_defs = [
        ("PilotAmberBounce", (PILOT_X, -0.18, -0.78), (1.0, 0.64, 0.24), 16.0, 0.28),
        ("CoPilotCyanGlow",  (COPILOT_X + 0.12, -0.16, -0.82), (0.24, 0.86, 1.0), 18.0, 0.30),
        ("OverheadCabinFill", (0.0, 0.56, 0.05), (0.95, 0.86, 0.72), 28.0, 0.45),
        ("AftWalkwayWarm",   (0.0, 0.30, 0.65), (0.92, 0.74, 0.52), 14.0, 0.35),
    ]
    for lname, lpos, lcol, lenergy, lrad in light_defs:
        ld = bpy.data.lights.new(lname, type="POINT")
        ld.color = lcol
        ld.energy = lenergy
        ld.shadow_soft_size = lrad
        lo = bpy.data.objects.new(lname, ld)
        lo.location = e2b(*lpos)
        scene.collection.objects.link(lo)
    sun_d = bpy.data.lights.new("SystemStarSun", type="SUN")
    sun_d.color = (1.0, 0.94, 0.84)
    sun_d.energy = 2.8
    sun_o = bpy.data.objects.new("SystemStarSun", sun_d)
    sun_o.rotation_euler = Euler((math.radians(52.0), math.radians(16.0), math.radians(-38.0)), "XYZ")
    scene.collection.objects.link(sun_o)

    scene.render.resolution_x = width
    scene.render.resolution_y = height
    scene.render.resolution_percentage = 100
    scene.render.image_settings.file_format = "PNG"
    scene.cycles.samples = samples
    scene.cycles.use_denoising = True
    scene.cycles.max_bounces = 6
    scene.cycles.diffuse_bounces = 3
    scene.cycles.glossy_bounces = 2
    scene.view_settings.view_transform = "AgX"
    try:
        scene.view_settings.look = "AgX - Medium High Contrast"
    except Exception:
        pass
    scene.view_settings.exposure = 0.25

    cam_data = bpy.data.cameras.new("CockpitCam")
    cam_data.clip_start = 0.04
    cam_data.clip_end = 100.0
    cam_obj = bpy.data.objects.new("CockpitCam", cam_data)
    scene.collection.objects.link(cam_obj)
    scene.camera = cam_obj

    shots = [
        # Shot 1: Atton's Left-Seat Forward Combat POV (hands on yoke & port throttle!)
        ("verify_eh_01_left_seat_forward.png", (-0.55, 0.02, 0.02), (-0.48, -0.26, -2.60), 74.0, True),
        # Shot 2: Atton Looking Right Across Cabin (Right Co-Pilot Leather Seat + Cyan Navicomputer + Center Walkway!)
        ("verify_eh_02_look_right_copilot.png", (-0.52, 0.02, 0.04), (0.68, -0.22, -0.58), 68.0, False),
        # Shot 3: Wide Cabin Rear 3/4 Showcase (Both Seats, Overhead Annunciators, Dual Mandibles & Port Throttle!)
        ("verify_eh_03_cabin_dual_seat.png", (-0.10, 0.22, 0.70), (0.00, -0.24, -1.20), 76.0, True),
    ]
    for fname, eye_e, tgt_e, fov, left_on_throttle in shots:
        pose_arm_e(arm_r_root, r_grip, (PILOT_X + 0.28, -0.52, -0.08), (0.10, 0.99, 0.0), -0.08)
        if left_on_throttle:
            pose_arm_e(arm_l_root, l_thr_grip, (PILOT_X - 0.30, -0.43, -0.02), (0.98, 0.18, 0.0), -0.06)
        else:
            pose_arm_e(arm_l_root, l_yoke_grip, (PILOT_X - 0.28, -0.52, -0.08), (-0.10, 0.99, 0.0), 0.08)

        eye_b, tgt_b = e2b(*eye_e), e2b(*tgt_e)
        cam_obj.location = eye_b
        cam_obj.rotation_euler = (tgt_b - eye_b).normalized().to_track_quat("-Z", "Y").to_euler()
        cam_data.lens_unit = "FOV"
        cam_data.angle = math.radians(fov)
        out_png = os.path.join(render_dir, fname)
        scene.render.filepath = out_png
        t0 = time.time()
        bpy.ops.render.render(write_still=True)
        print(f"[RENDERED] {out_png} ({width}x{height} @ {samples}spp) in {time.time() - t0:.1f}s")


# ================================================================================================
# 8. CLI ENTRYPOINT
# ================================================================================================

def main():
    argv = sys.argv[sys.argv.index("--") + 1:] if "--" in sys.argv else []
    ap = argparse.ArgumentParser(description="Bake photoreal left-seat Ebon Hawk cockpit & Atton pilot control GLBs")
    ap.add_argument("--out", default=os.path.abspath(os.path.join(SCRIPT_DIR, "..", "..", "assets", "space_ships")))
    ap.add_argument("--res", type=int, default=2048, help="Zone PBR bake resolution (default 2048)")
    ap.add_argument("--only", default="", help="Comma-separated subset: cockpit,yoke,arm_r,arm_l,renders")
    ap.add_argument("--renders", default="", help="Optional directory to save 1600x900 Cycles beauty renders")
    ap.add_argument("--samples", type=int, default=48, help="Cycles samples for verification renders")
    args = ap.parse_args(argv)

    os.makedirs(args.out, exist_ok=True)
    only = {x.strip() for x in args.only.split(",") if x.strip()}
    t_all = time.time()

    if not only or "cockpit" in only:
        build_ebon_hawk_cockpit(os.path.join(args.out, "ebon_hawk_cockpit.glb"), res=args.res)
    if not only or "yoke" in only:
        build_ebon_hawk_yoke(os.path.join(args.out, "ebon_hawk_yoke.glb"), res=args.res)
    if not only or "arm_r" in only:
        build_pilot_arm(+1.0, os.path.join(args.out, "pilot_arm_r.glb"), res=args.res)
    if not only or "arm_l" in only:
        build_pilot_arm(-1.0, os.path.join(args.out, "pilot_arm_l.glb"), res=args.res)
    if args.renders and (not only or "renders" in only):
        render_assembled_cockpit_views(args.out, args.renders, width=1600, height=900, samples=args.samples)

    print(f"[DONE] Baked Photoreal Left-Seat Ebon Hawk cockpit suite into {args.out} in {time.time() - t_all:.1f}s")


if __name__ == "__main__":
    main()
